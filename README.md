# Case Dados & IA Atlas: telemetria de um agente de CRM

Sistema pequeno em Rust com três componentes reais: um agente que usa tool calling com um modelo de IA, uma API de busca com PostgreSQL e autorização por OpenFGA, e a telemetria (traces, métricas e logs) dessas operações.

**Estado atual: E1, E2 e E3 aceitas; E4 implementada, aguardando aceite.** Existem o serviço de busca autorizada (`search-api`), o agente com `POST /tasks` e loop de tool calling, o Compose com PostgreSQL, OpenFGA (no PostgreSQL, em banco separado) e LGTM, a exportação dos três sinais verificada no backend, e a carga determinística do CRM e das relações de autorização, com verificação de consistência. Ainda não há experimento (E6). Plano completo em `Plano_Desenvolvimento_Case_Atlas.md`; decisões, pendências, provas e registro de tempo e uso de IA em `WORKLOG.md`.

**Uso de IA:** o código, os testes e os documentos foram produzidos com Claude Code, com revisão e decisões do autor. Os commits não trazem atribuição de IA, por política do projeto. O detalhamento está em `WORKLOG.md`, seção "Tempo e uso de IA".

## Requisitos

- Rust 1.100.0 e Cargo, para testes locais. Com rustup: `rustup toolchain install 1.100.0`.
- Docker com Compose v2.
- Espaço: as imagens fixadas ocupam cerca de 6 GB (a LGTM sozinha tem 3,8 GB). O build da imagem compartilhada precisa de espaço extra. Medido na E1 e na E2 em uma máquina com 8 CPUs, 7 GB de RAM e disco de 234 GB: o disco ficou em 97–98% de uso. Com essa folga, o LGTM chegou a limitar escritas em uma fase da E1 (ver limitações).

## Configuração

Copie `.env.example` para `.env` e preencha localmente. O `.env` nunca é versionado.

| Variável | Uso |
|---|---|
| `OPENROUTER_API_KEY` | Chave do OpenRouter. Lida do ambiente pela aplicação, sem ser impressa em logs ou erros. Configure um limite de crédito na própria chave. Usada pelo agente (E4). É obrigatória na subida do serviço `agent` e do teste real. |
| `POSTGRES_PASSWORD` | Senha do usuário `atlas` no PostgreSQL (banco `crm`). Sem ela, o Compose recusa a subida. |
| `OPENFGA_DB_PASSWORD` | Senha do papel `openfga` no PostgreSQL (banco `openfga`). Sem ela, o Compose recusa a subida. |
| `OPENFGA_STORE_ID` e `OPENFGA_MODEL_ID` | Store e modelo do OpenFGA, impressos por `seed load`. Não são segredos. A busca não sobe sem eles. |
| `CURSOR_HMAC_KEY` | Chave do HMAC do cursor da busca. Separada das demais, com ao menos 32 bytes aleatórios. Gere com `openssl rand -hex 32`. Trocá-la invalida os cursores em aberto. |

Variáveis dos serviços, com padrão já definido no Compose:

| Variável | Padrão no Compose | Uso |
|---|---|---|
| `BIND_ADDR` | `0.0.0.0:8080` (agente) e `0.0.0.0:8081` (busca) | Endereço de escuta do serviço |
| `AGENT_PORT` | `8080` | Porta do host publicada para o agente, em `127.0.0.1`. Use outra se `8080` estiver ocupada, como nesta máquina (`AGENT_PORT=18080`) |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | `http://lgtm:4318` | Receptor OTLP/HTTP. O exportador acrescenta o caminho de cada sinal |
| `DATABASE_URL` | montada pelo Compose no serviço `seed` | Conexão com o banco `crm` |
| `OPENFGA_URL` | `http://openfga:8080` no serviço `seed` | API HTTP do OpenFGA |
| `RUST_LOG` | `info` | Filtro dos logs e spans do `tracing` |

## Testes e verificações locais

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Os testes do crate `seed` cobrem o gerador: contagens do plano, 1.400 registros por usuário, 5.550 tuplas, determinismo e frequências variadas. Os testes do agente (`cargo test -p agent`) usam um OpenRouter e uma busca falsos, locais: exercitam limites, erros e o contrato do pedido, sem gastar crédito e sem ser o experimento. O teste de isolamento com o modelo real é `#[ignore]` e está na seção seguinte.

## Subir o ambiente

```sh
docker compose up -d --build
```

Endpoints publicados somente em `127.0.0.1`:

- Agente: `http://127.0.0.1:${AGENT_PORT:-8080}/health` (liveness) e `/ready` (readiness).
- Grafana: `http://127.0.0.1:3000`.

A API de busca não é publicada no host. Para testar sua prontidão, use um container na rede interna do Compose:

```sh
docker run --rm --network case-atlas_internal busybox:1.37 wget -qO- http://case-atlas-search-api-1:8081/ready
```

Build e subida medidos na E1: build da imagem em cerca de 2 min; agente e busca prontos em cerca de 4 s, com a imagem já construída. Não é medição de instalação limpa.

## Testes de integração

Quinze testes rodam contra o OpenFGA e o PostgreSQL reais, com a carga do seed já feita. Quatro cobrem a autorização (`seed`) e onze cobrem a busca (`search-api`), incluindo HTTP (403 para identidade ausente e inexistente, 400 para data impossível e controle no texto):

- privado do próprio time é permitido;
- privado de outro time é negado, nos dois sentidos;
- registro público é permitido a usuários de qualquer time;
- usuário inexistente é rejeitado pelo CRM e negado pelo OpenFGA;
- a busca devolve exatamente o conjunto autorizado, em ordem, sem perda nem repetição, atravessando candidatos negados;
- com orçamento pequeno, a busca interrompe, devolve cursor e o cursor completa o conjunto;
- cursor de outros filtros ou de outro usuário é rejeitado;
- falha do OpenFGA aborta a busca e não libera nenhum registro.

Eles estão marcados com `#[ignore]`: o `cargo test` normal não os roda. Rodam dentro da rede Compose, porque PostgreSQL e OpenFGA não publicam portas no host.

```sh
# 1. Subir os serviços e carregar os dados (uma vez).
docker compose up -d postgres openfga
docker compose --profile seed run --rm seed load

# 2. Rodar os testes. Compila o estágio `test` do Dockerfile na primeira vez (alguns minutos).
docker compose --profile test run --rm tests
```

Saída esperada: duas linhas `test result: ok`, com 6 e 4 testes passando. A imagem de teste precisa ser reconstruída quando o código muda: use `--build`. Sem `--build`, o Compose roda a imagem antiga, sem os testes novos. Se a store não existir, o teste para com a mensagem `rode seed load antes`.

## Carga e verificação (seed)

O serviço `seed` tem um perfil próprio: não sobe com o `up` normal.

```sh
# Carrega o CRM (5 times, 50 usuários, 5.000 registros, 500 públicos) e as relações no OpenFGA.
# Imprime OPENFGA_STORE_ID e OPENFGA_MODEL_ID: guarde-os para a busca (E3).
docker compose --profile seed run --rm seed load

# Confere: contagens, CRM contra a regra do plano, e, para cada usuário, o CRM contra o OpenFGA.
# Sai com código diferente de zero se houver divergência.
docker compose --profile seed run --rm seed verify
```

A carga é repetível: IDs determinísticos, `ON CONFLICT DO NOTHING` no CRM e `on_duplicate: ignore` nas tuplas. Uma segunda execução reaproveita a store `case-atlas` e o modelo mais recente. Se o modelo de autorização mudar, a store precisará ser recriada: o seed não migra modelos.

O modelo de autorização está em `crates/seed/authz/model.json`. Ele define `team#member`, `record#team`, `record#public` com wildcard tipado (`user:*`) e `record#viewer` como pertencimento ao time ou público.

### Volume de PostgreSQL já existente

O script `infra/postgres/01-openfga.sh` cria o papel e o banco do OpenFGA. O PostgreSQL só o executa em volume novo. Em volume que já existe, rode-o à mão, uma vez:

```sh
docker cp infra/postgres/01-openfga.sh case-atlas-postgres-1:/tmp/init.sh
docker exec -e OPENFGA_DB_PASSWORD="<valor do .env>" -e POSTGRES_USER=atlas -e POSTGRES_DB=crm \
  case-atlas-postgres-1 sh /tmp/init.sh
```

Substitua `<valor do .env>` pelo valor de `OPENFGA_DB_PASSWORD` sem colar o valor em logs. O script falha se o papel já existir; nesse caso, o banco já está criado.

## Busca autorizada (E3)

O serviço `search-api` expõe `POST /records/search` só na rede interna do Compose (`internal: true`), sem porta publicada no host. Nada fora dessa rede alcança a API.

**Simulação de identidade, não autenticação de produção:** o cabeçalho `x-user-id` é aceito como declaração do chamador, porque o case não tem autenticação. Quem alcança a rede interna pode enviar qualquer UUID. Em produção, a identidade viria de autenticação verificada, não de um cabeçalho.

- **Identidade:** o cabeçalho `x-user-id` (UUID do usuário), definido pelo agente. Nunca vem do corpo: um corpo com `user_id` é recusado com 422.
- **Corpo:** `filtros` (opcional: `texto`, `status` em `open`/`won`/`lost`, `valor_min`/`valor_max` como decimal com até duas casas, `fechamento_de`/`fechamento_ate` como `AAAA-MM-DD`), `limite` (1 a 100, padrão 20) e `cursor`.
- **Resposta:** `registros`, `proximo_cursor` (ausente quando não há mais candidatos) e `interrompido_por_orcamento`.
- **Como funciona:** candidatos vêm do PostgreSQL em ordem estável por `id`, com SQL fixo e valores por parâmetro. Cada candidato passa por um `check` do OpenFGA, sequencial, sem cache. Um orçamento de 500 candidatos examinados por chamada evita varreduras longas; se ele acabar antes de a página encher, a resposta traz `interrompido_por_orcamento: true` e um cursor para continuar.
- **Cursor:** opaco, sem estado no servidor. Guarda só a posição e o fingerprint dos filtros, assinados com HMAC-SHA256 sobre o usuário e o conteúdo. Qualquer cursor inválido, adulterado, de outro usuário ou de outros filtros recebe o mesmo erro `cursor_invalido`.
- **Falha do OpenFGA:** a busca inteira responde 503 `autorizacao_indisponivel`. Nenhum registro é devolvido.

Exemplo, de dentro da rede Compose (o agente é quem faz essa chamada):

```sh
docker run --rm --network case-atlas_internal busybox:1.37 wget -qO- \
  --header "x-user-id: <uuid de um usuário do seed>" --header "Content-Type: application/json" \
  --post-data '{"filtros":{"status":"open"},"limite":5}' http://case-atlas-search-api-1:8081/records/search
```

## Rede

- `internal`: rede sem saída para fora do host. Busca, banco, OpenFGA, seed e LGTM ficam aqui.
- `egress`: rede com saída. Usada pelo agente, para chamar o OpenRouter, e pelo serviço `tests`, só para o teste real de isolamento. A `search-api` não tem saída.

## Agente (E4)

`POST /tasks` executa uma tarefa de forma síncrona: o modelo escolhe a busca, a ferramenta roda, o resultado autorizado volta ao modelo e a resposta final sai na resposta HTTP. No host, a API responde na porta `AGENT_PORT` (no `.env` local está em 8090, porque 8080 é de outro projeto).

**Entrada:** `{"user_id": "<UUID>", "question": "..."}`. O `user_id` vem de quem chama, nunca do modelo: o agente o envia à busca no cabeçalho `x-user-id`. `question` tem de 1 a `AGENT_MAX_PERGUNTA_CHARS` caracteres (padrão 1000).

**Saída (200):** `status: "ok"`, `resposta`, `task_id`, `trace_id`, `metricas` (`chamadas_modelo`, `buscas`, `argumentos_invalidos`, `retentativas`) e `uso` (`tokens_entrada`, `tokens_saida`, `tokens_cache`, `tokens_raciocinio`, `custo`). Campo que o provedor não informa aparece como `"indisponível"`, nunca como zero. Um total com parcela indisponível também é `"indisponível"`.

**Erros:** envelope `{"error": {"code", "message", "detail"?}}`, com `task_id` e `trace_id`.

| HTTP | `status` / `code` | Quando |
|---|---|---|
| 400 | `pedido_invalido`, `usuario_invalido`, `pergunta_invalida` | corpo fora do contrato, `user_id` que não é UUID, pergunta vazia ou longa demais |
| 403 | `usuario_invalido` | o usuário não existe no CRM (a busca recusou) |
| 422 | `limite_chamadas_modelo` | o limite de chamadas ao modelo acabou antes da resposta final |
| 422 | `argumento_invalido` | o modelo mandou argumentos inválidos duas vezes |
| 503 | `falha_dependencia` | modelo ou busca indisponível depois das retentativas; nenhuma resposta é inventada |
| 504 | `timeout_total` | o tempo total da tarefa esgotou |

**Loop:** cada resposta do modelo é guardada como veio. Cada `tool_call` recebe um resultado com o mesmo `tool_call_id`, inclusive quando há várias na mesma resposta. Argumento inválido recebe um erro estruturado na primeira vez, e o modelo pode corrigir; na segunda, a tarefa encerra. `search_records` aceita só os filtros do contrato (`texto`, `status`, `valor_min`, `valor_max`, `fechamento_de`, `fechamento_ate`, `limite`, `cursor`); campo extra é recusado.

**Limites (variáveis de ambiente, com o padrão do plano):**

| Variável | Padrão | Regra |
|---|---|---|
| `AGENT_MAX_CHAMADAS_MODELO` | 6 | conta cada tentativa, inclusive as retentativas |
| `AGENT_MAX_BUSCAS` | 4 | excedente recebe `limite_buscas` ao modelo, sem consumir busca |
| `AGENT_RETENTATIVAS` | 2 | só para falhas transitórias: tempo, conexão, 429 e 5xx |
| `AGENT_ESPERA_BASE_MS` | 500 | dobra a cada retentativa (500 ms, 1 s), com teto de 30 s |
| `AGENT_TIMEOUT_TOTAL_S` | 120 | prazo da tarefa inteira |
| `AGENT_TIMEOUT_MODELO_S` / `AGENT_TIMEOUT_BUSCA_S` | 60 / 10 | prazo por dependência |
| `AGENT_MAX_TOKENS` | 512 | limite de saída de cada chamada |

As esperas entre retentativas ficam em spans `retry.wait`, com o atraso em milissegundos.

**Modelo:** `mistralai/mistral-small-2603`, fixado no código. Cada requisição envia `provider.only = ["mistral/zdr"]`, `allow_fallbacks: false`, `require_parameters: true`, `reasoning.effort: "none"`, `temperature: 0`, `seed: 42` e `tool_choice: "auto"`. Raciocínio, temperatura e seed são melhor esforço do provedor, não garantia.

**Segredo:** `OPENROUTER_API_KEY` é obrigatória e vem só do ambiente. A configuração não implementa `Debug` e os erros citam o nome da variável, nunca o valor.

**Telemetria:** spans `agent.task` (com `ops.category=task`), `llm.call`, `tool.search_records`, `search.request` e `retry.wait`. Não entram pergunta, resposta, texto buscado, argumentos nem registros do CRM. Dos filtros, só os nomes aparecem (`tool.filters`, por exemplo `texto,status`). A verificação dos marcadores sintéticos nos traces e nos logs de todos os serviços foi manual, sobre o LGTM real; o procedimento e o resultado estão no WORKLOG (não há teste automático para isso).

**Como rodar:**

```sh
docker compose up -d agent
curl -s -X POST http://127.0.0.1:8090/tasks -H 'content-type: application/json' \
  -d '{"user_id":"<UUID de um usuário do seed>","question":"Quais oportunidades estão em aberto?"}'
```

**Testes:** `cargo test -p agent` roda os testes de desenvolvimento do loop. Eles usam um OpenRouter e uma busca falsos, locais, que conferem o contrato do pedido e o `tool_call_id`. Não gastam crédito e não são o experimento. A execução real está no WORKLOG, com evidência sanitizada.

**Limitações da E4:** propagação de `traceparent` para a busca fica para a E5. Latência e volume não foram medidos (E6). O custo é o que o provedor informa na resposta; a API de generation confirma o mesmo valor, mas o `/key` pode demorar a refletir o gasto.

**Teste de isolamento com o modelo real (E4):** gasta crédito, por isso não roda com a suíte. Compara o resultado de duas tarefas de times diferentes e uma tentativa de burla com a regra do CRM, e só imprime contagens e `fora_da_permissao=0`. Requer `OPENROUTER_API_KEY` no `.env` e autorização explícita:

```sh
docker compose --profile test run --rm tests cargo test --locked -p agent real_ -- --ignored --nocapture
```

## Modelo e endpoint

- Modelo: Mistral Small 4, `mistralai/mistral-small-2603`, escolhido e aprovado pelo autor. A validação operacional ocorre no piloto.
- Requisições fixam o provedor com `provider.only` = `mistral/zdr`, `allow_fallbacks: false` e `require_parameters: true`.
- Raciocínio desligado com `reasoning.effort: "none"`.

**Limitação de verificação do endpoint:** a fixação é enviada na requisição, mas a resposta da API informa só o provedor (`Mistral`), não a tag do endpoint efetivo. A consulta de geração pelo ID (`GET /api/v1/generation`) também não traz a tag. Portanto, a confirmação do endpoint efetivo não é possível pela resposta. O relatório declara o provedor como verificado e a tag como fixada na requisição, não como comprovada.

## Limitações conhecidas

- **Disco quase cheio:** o host está com 99% de uso (2,9 GB livres após o build do estágio de teste). O LGTM chegou a limitar escritas (`throttling writes`) durante a E1. Esse bloqueio sumiu depois de recriar o LGTM, mas a causa não foi isolada além do aviso de disco. Com mais uso de disco, o risco volta.
- **Tempo de inicialização medido só em ambiente aquecido** (imagem já construída). Não há medição de instalação limpa; não há número para o limite de 15 minutos da entrega.
- **Testes de integração exigem os serviços no ar:** `cargo test` normal cobre só o gerador. Os quatro testes de autorização rodam com `docker compose --profile test run --rm tests`. A consistência completa entre CRM e OpenFGA (50 usuários) continua no comando `seed verify`.
- **Limite do OpenFGA:** a verificação usa a listagem em streaming, porque a listagem comum devolve no máximo 1.000 objetos por padrão, e cada usuário tem 1.400. A busca da E3 usará `check` por candidato, não listagem.
- **Cursor por posição (E3):** a posição revela, indiretamente, quantos candidatos foram negados. O cursor é vinculado ao usuário por HMAC e não expira. Base64url é codificação, não sigilo.
- **Prontidão:** a busca espera PostgreSQL e OpenFGA antes de aceitar tráfego, mas `/ready` só confirma que o processo está de pé.
- **Logs fora de span:** os logs são emitidos dentro de spans (`ops.startup`, `ops.listen`, `ops.probe`, `ops.seed`), então carregam `trace_id`. Não foi auditado se bibliotecas de terceiros emitem logs fora de span.
- **Chave do OpenRouter** verificada em 27/11/2026 é de conta gratuita (`is_free_tier`), com limite de US$ 0,50 configurado na chave.
- **Segredos no Compose:** as URLs de conexão do `seed` e do OpenFGA são montadas com a senha a partir do `.env`. Ficam visíveis em `docker inspect` na máquina local. Não são publicadas em lugar nenhum.

## Telemetria, privacidade e retenção (E5)

### Perfis do Compose

- `tests` (perfil `test`): roda os testes sem `OPENROUTER_API_KEY` e sem a rede `egress`. Não tem acesso à internet, só ao banco, ao OpenFGA, à busca e ao LGTM. Use:

  ```sh
  docker compose --profile test run --rm --build tests
  ```

- `tests-real` (perfil `real`): o único serviço com a chave e a rede `egress`. Só para o teste com o modelo real, com teto de custo. Use:

  ```sh
  docker compose --profile real run --rm tests-real
  ```

Nenhum dos dois imprime a chave. O `.env` continua fora do git.

### Trace de ponta a ponta

Uma tarefa gera uma árvore: `agent.task` → `llm.call` → `tool.search_records` → `search.request` → `busca.requisicao` (search-api) → `busca.registros` → `authorization.phase` → `openfga.check`, com `db.acquire`/`db.query` e `retry.wait` quando houver retentativa. O agente envia o `traceparent` (W3C) à busca.

Para gerar os traces de teste sem custo, com os `trace_id` impressos: `docker compose --profile test run --rm tests cargo test --locked -p agent integracao_telemetria -- --ignored --nocapture`. Esse teste roda tudo numa única sessão de telemetria (o subscriber global só pode ser instalado uma vez por processo).

### Consultas (TraceQL e PromQL)

Os endereços estão dentro do contêiner `lgtm`, porque só a porta 3000 (Grafana) é publicada. Exemplo:

```sh
docker compose exec -T lgtm curl -s localhost:3200/api/traces/<trace_id>            # Tempo
docker compose exec -T lgtm curl -s -G localhost:9090/api/v1/query --data-urlencode 'query=...'   # Prometheus
```

TraceQL (Tempo, `localhost:3200/api/search?q=...`):

- Tarefas: `{ name = "agent.task" }` (validada: retorna tarefas reais)
- Checks de autorização: `{ name = "openfga.check" }` (validada)
- Spans da busca: `{ resource.service.name = "search-api" }` (validada)
- Tarefas com status ok: `{ span.task.status = "ok" }` (validada)
- Buscas com erro: `{ name = "search.request" && status = error }`: **não validada** (nesta execução não houve erro; a consulta é só sintaxe até haver um trace com erro)
- Não funciona para o marcador de controle: `{ span.controle = "MARCA-CONTROLE-6f0e" }` retornou 0, embora o trace seja lido pelo ID. Ver WORKLOG, "Limitações da E5".

PromQL (Prometheus, uma consulta por linha):

- Tarefas por resultado: `sum by (task_status) (atlas_tarefa_total)`
- Latência média por etapa (cada uma é `soma / contagem` do histograma):
  - tarefa: `sum(atlas_tarefa_duracao_seconds_sum) / sum(atlas_tarefa_duracao_seconds_count)`
  - modelo: `sum(atlas_llm_duracao_seconds_sum) / sum(atlas_llm_duracao_seconds_count)`
  - busca vista pelo agente: `sum(atlas_busca_cliente_duracao_seconds_sum) / sum(atlas_busca_cliente_duracao_seconds_count)`
  - busca no servidor: `sum(atlas_busca_duracao_seconds_sum) / sum(atlas_busca_duracao_seconds_count)`
  - banco: `sum(atlas_db_duracao_seconds_sum) / sum(atlas_db_duracao_seconds_count)`
  - autorização: `sum(atlas_authorization_duracao_seconds_sum) / sum(atlas_authorization_duracao_seconds_count)`
- Tokens por tipo: `sum by (llm_token_tipo) (atlas_llm_tokens_total)`
- Custo informado pelo provedor: `sum(atlas_llm_custo_usd_USD_total)`
- Candidatos por decisão: `sum by (busca_decisao) (atlas_busca_candidatos_total)`
- Falhas de exportação: `sum by (atlas_sinal) (atlas_telemetry_falhas_exportacao_total)`

Os valores medidos com dados reais estão no WORKLOG, seção "Verificações da E5".

### Privacidade

- **Lista de atributos permitidos** por sinal, em `crates/telemetry/src/permitidos.rs`. Atributo fora da lista é descartado pelo teste. Teste de controle: o marcador de controle aparece no Tempo, então a busca nos sinais funciona.
- Marcadores sintéticos (`MARCA-…`) na pergunta, em filtros e em erros não aparecem em nenhum trace de tarefa.
- Erros de OpenFGA, do banco e do modelo carregam só a categoria (`erro.categoria`), nunca a mensagem nem o conteúdo.
- Rótulos de métrica vêm de listas fixas. Nenhum rótulo recebe ID, pergunta ou filtro.
- Referência de usuário só como HMAC.

### Retenção

- **Configuração neste repositório**:
  - Loki: `infra/lgtm/loki-config.yaml` (`retention_period: 336h`, `compactor.retention_enabled: true`). Verificado no `/config`.
  - Prometheus: `--storage.tsdb.retention.time=30d` via `PROMETHEUS_EXTRA_ARGS` no `compose.yaml`.
- **Padrão do Tempo, não configurado por nós** (`grafana/otel-lgtm:0.41.2`): `block_retention` de 336h (14 dias). Evidência: o arquivo `/otel-lgtm/tempo-config.yaml` da imagem não tem nenhuma chave de retenção, e a configuração efetiva (`/status/config`) mostra 336h. Tentamos fixar o valor com a chave `compactor` no nível superior; o Tempo 3.1.1 recusou, então não há configuração própria.
- **Recomendação, não implementado**: o `lgtm` não tem volume no Compose, então os dados somem ao recriar o contêiner. Para retenção real, é preciso um volume nomeado para cada componente.

### Limitações

- Logs: lidos do Loki para tarefas reais e de teste, com trace_id igual ao do Tempo. Um processo de longa duração que estava vivo desde 28/11 nunca exportou os próprios logs, e a causa não foi identificada (ver WORKLOG, "Limitações da E5").
- Busca TraceQL pode voltar vazia logo depois de um trace ser gravado, por um tempo. A consulta por ID (`GET /api/traces/<id>`) não falha.
- Sem CPU, memória, bytes ou exemplars.
- Custo só informado pelo provedor; custo estimado não foi implementado.
- Consulta instantânea no Prometheus não mostra séries de processos encerrados.

