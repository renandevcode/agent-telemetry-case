# WORKLOG

Atualizado em 27/11/2026. Plano de referência: `Plano_Desenvolvimento_Case_Atlas.md` (v1.3).

## Checklist

**E0: documental concluída; saída obrigatória pendente.** O plano exige modelo, orçamento e horas fechados antes de marcar a E0 como concluída.

- [x] Leitura do enunciado (PDF de 3 páginas) e do plano v1.3
- [x] Ambiente medido (abaixo) e Rust instalado
- [x] Endpoint do Mistral Small 4 consultado na API pública em 27/11/2026: três tags, status 0, uptime de 30 min em 100%, parâmetros necessários suportados (nenhuma chamada paga)
- [x] Repositório próprio em `case_atlas/`, branch `main`, identidade local, remoto `origin` configurado sem push
- [x] `.gitignore`, `CLAUDE.md`, `WORKLOG.md` e `.claude/settings.json`
- [x] Chave `OPENROUTER_API_KEY` presente em `.env` (lida do ambiente, sem exibir valor). Limite da chave: US$ 50, não US$ 0,50; a conta está como free tier. Teto de US$ 0,50 garantido pelo tamanho da requisição, não pelo limite da chave (ver verificações)
- [x] Uma chamada real ao `mistralai/mistral-small-2603`, com raciocínio desligado, roteamento `mistral/zdr` e sem fallback: HTTP 200, custo US$ 0,0000048
- [x] Limite da chave reduzido para US$ 0,50 no painel, confirmado por `GET /api/v1/key`: `limit` 0,5, `limit_remaining` 0,4999952, uso US$ 0,0000048. Sem reset automático de limite; expiração em 27/12/2026
- [ ] Piloto completo com os cinco cenários (pendente; depende de autorização de orçamento)
- [x] `.env` ignorado pelo git (`.gitignore`) e pelo Docker (`.dockerignore`); `.env.example` com nomes e sem valores
- [ ] Aplicação lê `OPENROUTER_API_KEY` do ambiente e não imprime a chave: não verificável até existir código (E1 em diante)
- [ ] Saldo, limites da chave e concorrência verificados (depende da chave)
- [x] Modelo escolhido e aprovado por Renan: Mistral Small 4, `mistralai/mistral-small-2603`
- [ ] Validação operacional do Mistral no piloto, nos cinco cenários do case (pendente; depende de chave e orçamento)
- [ ] Confirmação do endpoint na primeira chamada real: tag efetiva, reasoning desligado (pendente; depende de chave)
- [ ] Orçamento autorizado por Renan (nenhum gasto autorizado; o envelope do plano é proposta)
- [ ] Horas disponíveis e marcos de E6–E8 e revisão de domínio (pendente de Renan)
- [ ] Data de apresentação, até 08/12/2026 (decisão de Renan)
- [x] E1: aceita em 27/11/2026, com as provas listadas em "Verificações da E1"
  - [x] Workspace com `common`, `telemetry`, `agent` e `search-api`; health, readiness e erro em envelope
  - [x] Testes: 5 passam (`cargo test --workspace`); `clippy -D warnings` e `fmt` limpos
  - [x] Exportação OTLP dos três sinais verificada no backend: traces (Tempo), métricas (Mimir) e logs com `trace_id` (Loki)
  - [x] Compose com PostgreSQL 16.16, OpenFGA v1.23.0 (memória) e LGTM 0.41.2 sobe; rede interna `internal: true`
  - [x] Build da imagem compartilhada (`docker compose build`) concluído
  - [x] Tempo de inicialização medido: agente e busca prontos em cerca de 4 s com imagem já construída (ambiente aquecido, não instalação limpa)
- [x] E2: aceita em 28/11/2026, com as provas listadas em "Verificações da E2 (aceite)"
  - [x] Migração do CRM (`crates/seed/migrations/0001_crm.sql`): teams, users, crm_records, com CHECKs e chaves com RESTRICT
  - [x] Gerador determinístico (função pura, semente fixa): 5 times, 50 usuários, 5.000 registros, 500 públicos, 5.550 tuplas
  - [x] OpenFGA no PostgreSQL, em banco separado (`openfga`, papel próprio); migração em serviço one-shot
  - [x] Modelo de autorização em `crates/seed/authz/model.json`, com wildcard tipado `user:*`
  - [x] Carga repetível: IDs determinísticos, `ON CONFLICT DO NOTHING` e `on_duplicate: ignore`
  - [x] Espera por prontidão do PostgreSQL e do OpenFGA antes da carga
  - [x] `seed verify`: CRM contra a regra do plano, e para cada usuário o CRM contra o OpenFGA (1.400 cada), e usuário inexistente rejeitado
  - [x] Testes de integração (`cargo test -- --ignored`, via `docker compose --profile test run --rm tests`): privado próprio permitido, privado de outro time negado nos dois sentidos, público permitido, usuário inexistente rejeitado
  - [x] Provas de divergência: remover uma tupla pública faz `verify` falhar (40 usuários de outros times); recarregar restaura (0)
  - [x] Commits da E2 feitos e enviados à `main` (ver histórico)
- [x] E3: aceita por Renan em 28/11/2026, com o teste de HTTP para `x-user-id` ausente e inexistente. Lacunas registradas como limitações: orçamento que acaba exatamente no último candidato, e latência (E6)
  - [x] Cliente OpenFGA movido para `common::openfga`, com span `openfga.check` por check (decisão e duração)
  - [x] Cursor por posição, assinado com HMAC-SHA256 sobre usuário e conteúdo; erro único `cursor_invalido`
  - [x] SQL fixo e parametrizado; filtros validados; ordenação estável por `id`
  - [x] Um check por candidato, sequencial, sem cache; orçamento de 500 candidatos por chamada
  - [x] Identidade só por `x-user-id`; corpo com `user_id` é recusado (422)
  - [x] Falha do OpenFGA aborta a busca (503) sem liberar registros
  - [x] Testes de integração: 6 da busca (autorizados, paginação atravessando negados, orçamento, cursor de outros filtros/usuários, falha do OpenFGA, inexistente) e 4 da autorização
  - [ ] Aceite de Renan
  - [ ] Push: bloqueado (ver "Publicação")
- [~] E4: implementada, com provas reais; aguarda aceite de Renan
  - [x] `POST /tasks` com validação de entrada e envelope de erro
  - [x] Loop de tool calling: `tool_call_id`, várias tool calls na mesma resposta, argumento inválido com uma correção
  - [x] Limites configuráveis (chamadas, buscas, entrada, timeouts, retentativas com espera registrada)
  - [x] Identidade vinda da tarefa, nunca do modelo
  - [x] Uso por chamada com ausência como "indisponível"
  - [x] Telemetria sem conteúdo (verificado manualmente em traces e logs reais)
  - [x] Execução real: tarefa com busca, tarefa sem resultado, falha de dependência
  - [ ] Aceite de Renan; push feito por Renan
- [~] E5: implementada, com provas reais no Tempo, Prometheus e `/key`; aguarda aceite de Renan
- [x] E6: linha de base aceita por Renan (29/11/2026), com o desvio da checagem de completude declarado (modelo real)
- [x] E7: análise, carga direta e candidatas entregues em 29/11/2026. Nenhuma implementação. Aguarda decisão de Renan (ver "Pendências com Renan (E7)")
- [ ] E8 a E10: não iniciadas

## Ambiente (medido em 27/11/2026)

- SO: Ubuntu 22.04.5 LTS, kernel 6.8.0-149-generic. 8 CPUs, 7 GB de RAM.
- Git 2.34.1. Docker 29.4.3 (daemon ativo). Docker Compose v5.1.3.
- Rust: `cargo 1.100.0`, `rustc 1.100.0`, instalados por rustup com perfil minimal no diretório do usuário, fora do projeto.
- Claude Code 2.1.332.
- Disco: 11 GB livres em `/` (96% usado). Antes da E1, o Docker usa 47,7 GB em imagens (8,7 GB recuperáveis), 28,2 GB em cache de build (16,7 GB recuperáveis), 5,1 GB em volumes (0,5 GB recuperáveis) e 262 MB em containers parados. `target/` ainda não existe; o rustup ocupa 600 MB e o cargo, 21 MB, fora do projeto.
- Conclusão: 11 GB livres não bastam com folga para as imagens PostgreSQL, OpenFGA e LGTM, mais o build do workspace e o `target/`. Proposta, sem executar: `docker builder prune` (libera até 16,7 GB de cache de build) e `docker image prune` (imagens sem tag). Aguardando confirmação de Renan. Nenhuma imagem ou volume existente deve ser removido sem aviso.

## Decisões

1. **Repositório:** `git init` em `case_atlas/`, branch `main`. O repositório externo do diretório pai ignora `case_atlas/` por `.git/info/exclude`, sem alterar as mudanças alheias.
2. **Identidade:** definida só localmente neste repositório, com o nome do autor e o e-mail configurados. A configuração global não foi alterada.
3. **Remoto:** `origin` = `https://github.com/renandevcode/agent-telemetry-case.git`. Nenhum push feito.
4. **Atribuição:** `.claude/settings.json` com `attribution` (`commit` e `pr` vazios, `sessionUrl` false). O mesmo valor já existe na configuração de usuário do Claude Code. Não é configuração local da máquina: o arquivo versionado é a política do projeto. Compatibilidade pelo changelog do Claude Code: `attribution.sessionUrl` desde a 2.1.183; `"attribution": false` desde a 2.1.281. As chaves `commit` e `pr` não aparecem no changelog; a verificação será feita no primeiro commit, confirmando que nenhum trailer foi adicionado.
5. **Modelo:** Mistral Small 4 (`mistralai/mistral-small-2603`), escolhido e aprovado por Renan. Endpoint proposto `mistral/zdr` (US$ 0,15 de entrada e US$ 0,60 de saída por milhão; ZDR), a confirmar na primeira chamada real. Validação no piloto com os cinco cenários. Qwen3.8 Flash fica só como alternativa diante de problemas recorrentes comprovados. Um dado pontual de uptime não reabre a escolha.
6. **Reasoning:** Mistral aceita `reasoning.effort: "none"` e vem desligado por padrão. Proposta: enviar `none` explicitamente e confirmar na primeira chamada real pelo `usage`.
7. **Cursor da busca:** sem estado no servidor, com posição na ordem estável, fingerprint dos filtros e HMAC-SHA256 vinculado ao usuário. Sem expiração, por decisão de Renan. Quanto à posição: é o número do candidato examinado na ordem estável (`id` UUID, após os filtros), não o ID do último candidato. Motivo: um ID de candidato negado ficaria legível pelo usuário em base64. Sem expiração, um cursor vazado só permite repetir a mesma página do mesmo usuário com os mesmos filtros, algo que ele já pode consultar.
8. **Arquivos:** o PDF do enunciado fica na pasta e é ignorado pelo `.gitignore`, por ser material de terceiros. O plano é versionado.
9. **Nome do plano:** `Plano_Desenvolvimento_Case_Atlas.md`, sem o sufixo "(1)".

- **OpenFGA no PostgreSQL** (E2), banco e papel separados do CRM, com migração do OpenFGA em serviço one-shot. Motivo: o plano exige bancos separados e o armazenamento em memória não é reprodutível entre reinícios.
- **Verificação por listagem em streaming**, não por listagem comum: a listagem comum devolve no máximo 1.000 objetos por padrão, e cada usuário tem 1.400. Confirmado no OpenFGA 1.23.0.
- **Escrita com `on_duplicate: ignore`:** confirmado na API 1.23.0, uma tupla repetida não gera erro. Isso torna a carga repetível.
- **Store e modelo:** store `case-atlas` localizada pelo nome; modelo criado só se a store não tiver nenhum. Mudança de modelo exige recriar a store (o seed não migra modelos).
- **Gerador:** semente de valores `20261127`, separada da semente do modelo do experimento (conceitos distintos). Usa splitmix64 escrito no próprio crate, sem dependência extra.
- **Migrações:** embutidas no binário com `sqlx::migrate!`, para que a imagem não precise de arquivos extras.
- **Conexões sem TLS** (`sqlx` e `reqwest` sem TLS): a rede Compose é interna e sem publicação de portas.
- **Seed fora do `up`:** perfil `seed`, `restart: no`, para não entrar em loop.

## Pendências e dependências de Renan

- Criar a chave no OpenRouter, com limite de crédito próprio, e exportar `OPENROUTER_API_KEY`. Não colar a chave na conversa.
- Autorizar orçamento e piloto. Teto de reembolso do enunciado: R$ 70.
- O piloto usa os critérios de aceite do plano, seção 2.
- Relatar a Renan qualquer impedimento real do endpoint antes de propor troca de modelo.
- Autorizar a limpeza do cache de build do Docker: `docker builder prune --filter until=168h`. Remove só cache sem uso há mais de 7 dias, até 16,6 GB. Não remove imagens, containers nem volumes. Sem essa limpeza, o build da imagem e os logs no LGTM ficam bloqueados.
- Subir o limite da chave do OpenRouter antes da linha de base, com base na estimativa pós-piloto.
- Autorizar piloto e orçamento. Não autorizado nesta etapa; a E1 não faz chamadas pagas.
- Push e PR: autorizados por Renan. Publicação em branches `e1` e `e2` (não na `main`): PR #1 `e1` → `main` e PR #2 `e2` → `e1`. O repositório é público; o e-mail de autor nos metadados dos commits já está no histórico local e foi aceito por Renan. A varredura de segredos (conteúdo e histórico) não achou valores de `.env` nem chaves.
- ~~Autorizar, ou não, a limpeza de cache de build e imagens do Docker, para liberar espaço antes da E1.~~ Feito: `docker builder prune --filter until=168h`, aprovado por Renan. Liberou 5,18 GB (menos que a estimativa de 16,6 GB; o restante do cache recuperável é recente e não foi tocado).
- Informar horas disponíveis, marcos e a data de apresentação.
- Confirmar o primeiro commit. Push só com confirmação explícita.

## Tempo e uso de IA

- Tempo real: não registrado. Renan informa as horas reais; não estimar retroativamente.
- Uso de IA: o código, os testes, o Compose, o Dockerfile e os documentos foram produzidos com Claude Code (modelo de IA da Anthropic), em sessões de 27/11/2026, com revisão e decisões de Renan. Cobre leitura das fontes, pesquisa de documentação oficial, revisão do plano, criação dos documentos da E0 e a implementação da E1. Os commits não trazem atribuição de IA, por política do projeto (`.claude/settings.json`); esta seção é o registro dessa autoria.
- Horas reais de Renan: a registrar. Não estimar retroativamente.

## Verificações da E0

- API pública do OpenRouter: endpoints do Mistral Small 4 (re-verificados em 27/11/2026), parâmetros suportados e preços de referência.
- `cargo --version` e `rustc --version` executados após a instalação.
- `git config --local --list`: identidade e remoto como decididos. `git config --global` inalterado.
- `git check-ignore`: `case_atlas/` ignorado pelo repositório externo.
- `git check-ignore -v .env`: ignorado por `.gitignore:2`. `.dockerignore` lista `.env`. `git status --ignored` mostra `.env` como ignorado e não rastreado.
- E1 (27/11/2026), validação local e com backend:
  - Testes: `cargo test --workspace`, 5 passam. `cargo clippy --workspace --all-targets -- -D warnings`: sem avisos. `cargo fmt --check`: limpo.
  - Exportação: os binários de depuração enviaram `/v1/traces`, `/v1/metrics` e `/v1/logs` (protobuf, `application/x-protobuf`) a um receptor local. Os 4 logs trazem `trace_id` de spans existentes. Verificação por busca nos bytes do protobuf: heurística de desenvolvimento, não prova formal.
  - Backend LGTM (rede interna, consultas por dentro da rede): Tempo recebeu traces de `agent` (`ops.startup`, `ops.probe`). Mimir/Prometheus recebeu `atlas_ops_probes_total` com `ops_category=infra`, `probe_kind=readiness`, para `agent` e `search-api`.
  - Logs no Loki (primeira tentativa): 0 streams. Causa: WAL do LGTM limitou escritas (`disk usage exceeded threshold, throttling writes usage_percent=93.27%`) com o disco do host em 97–99%. Resolvido depois de recriar o LGTM: ver "Verificações da E1 (aceite)".
  - Encerramento: SIGTERM resultou em saída código 0 nos dois serviços de teste.
  - Compose: `docker compose config` válido. Sem `POSTGRES_PASSWORD` no `.env`, o compose recusa a subida, com mensagem clara. A senha local foi gerada e gravada no `.env` sem exibição.
  - Imagens fixadas e baixadas: `postgres:16.16` (667 MB), `openfga/openfga:v1.23.0`, `grafana/otel-lgtm:0.41.2` (3,83 GB), `debian:trixie-slim`, `rust:1.100.0-slim-trixie` (1,28 GB), `busybox:1.37` (teste).
  - Versões dentro do LGTM 0.41.2 (pelos logs de inicialização): OpenTelemetry Collector v0.165.0, Grafana v13.3.1, Prometheus v3.16.0, Loki v3.7.10, Tempo v3.1.1.
  - Crates (de `Cargo.lock`, 145 pacotes): axum 0.8.9, tokio 1.54.1, tower 0.5.3, serde 1.0.229, serde_json 1.0.154, tracing 0.1.44, tracing-subscriber 0.3.23, tracing-opentelemetry 0.34.0, opentelemetry 0.33.1, opentelemetry_sdk 0.33.1, opentelemetry-otlp 0.33.1, opentelemetry-appender-tracing 0.33.1, reqwest 0.13.5. Toolchain: rustc 1.100.0.
  - Disco: 3,9 GB livres após baixar as imagens. Dependência de execução: os binários dependem só da libc (sem OpenSSL).
  - Imagem compartilhada: `Dockerfile` escrito, não construído. O build precisa de espaço.
  - Chamadas pagas nesta etapa: nenhuma.
- Chamada real ao `mistralai/mistral-small-2603` (27/11/2026), uma única, com `temperature` 0, `seed` 42, `max_tokens` 16, `reasoning.effort` none, `provider.only` = `mistral/zdr`, `allow_fallbacks` false, `require_parameters` true:
  - HTTP 200, `finish_reason` stop, conteúdo `ok`.
  - Provedor efetivo: `Mistral`, status 200, latência do provedor 363 ms, região de dados `global`. A consulta `GET /api/v1/generation` traz um `endpoint_id` (UUID), mas a listagem pública de endpoints não traz esse UUID, então a tag `zdr` não foi comprovada pela resposta. A fixação por `provider.only` foi aceita e não houve fallback; a confirmação exata da tag fica como pendência.
  - Usage: prompt 24, completion 2, total 26, cached_tokens 0, cache_write_tokens 0, reasoning_tokens 0.
  - Custo informado pelo provedor: US$ 0,0000048. Conferência: 24 × 0,15/M + 2 × 0,60/M = US$ 0,0000048, batendo com a fórmula.
  - Raciocínio: `reasoning_tokens` 0 e campo `reasoning` ausente na mensagem. Raciocínio desligado nesta chamada.
  - Limite da chave lido por `GET /api/v1/key`: US$ 50, uso US$ 0 antes da chamada, `is_free_tier` true. Não há API para alterar o limite com esta chave.
  - Saída bruta da chamada guardada fora do repositório, em scratchpad. Não versionada.
- Decisão do Mistral Small 4: confirmada por Renan na mensagem de 27/11/2026, "o modelo já foi escolhido e aprovado por mim". Não é provisória.

## Verificações da E1 (aceite)

Executadas em 27/11/2026, com o disco do host em 97%. Nenhuma chamada paga. Nenhum segredo exibido.

- Limpeza autorizada: `docker builder prune --filter until=168h -f`. Liberou 5,18 GB. Imagens, containers e volumes não foram tocados. Disco depois: 214 GB usados, 8,2 GB livres (97%).
- Build: `docker compose build` → código de saída 0, 116 s, imagem `case-atlas:local` com um único build do workspace (`cargo build --release --workspace --bins --locked`).
- Subida e prontidão: `AGENT_PORT=18080 docker compose up -d --build` → código 0 em 2,3 s. Medido desde o início do `up`: `agent /ready` 200 em 4,0 s; `search-api /ready` 200 em 3,5 s. Porta 8080 do host estava ocupada por outro projeto (`projectx-local-web`), por isso o `AGENT_PORT`. Ambiente aquecido: a imagem já existia; não é medição de instalação limpa.
- Logs no Loki (LogQL, consulta por dentro da rede `internal`):
  - `{service_name="agent"} | trace_id="6f7d5d26f298c22d141c679d93022e0f"` → 1 stream, linha `prontidão verificada`.
  - Labels do Loki: `["service_name"]`. Os metadados `trace_id`, `span_id` e `scope_name` ficam como metadados estruturados.
- Trace no Tempo: `GET /api/traces/6f7d5d26f298c22d141c679d93022e0f` → 1 span, `ops.probe`. O `traceId` do Tempo vem em base64 (`b31dJvKYwi0UHGedkwIuDw==`), que decodificado em hex é `6f7d5d26f298c22d141c679d93022e0f`, o mesmo trace do log.
- Métrica no Prometheus do LGTM (`atlas_ops_probes_total`): `agent` 7 e `search-api` 2, com `ops_category=infra` e `probe_kind=readiness`.
- Encerramento: `docker compose ps` mostra os serviços subidos. O SIGTERM com código 0 foi verificado antes, nos containers de teste.
- Diagnóstico do Loki: recriei o LGTM temporariamente com `ENABLE_LOGS_ALL=true` (o próprio LGTM oferece a variável) para ver os erros internos. Encontrei o aviso de disco do WAL. Depois removi a variável e recriei o LGTM com a configuração padrão. A causa exata do bloqueio anterior não foi isolada além do aviso de disco; o bloqueio desapareceu após a recriação, com o disco ainda em 97%. Isso é risco registrado, não resolvido.
- Limitação registrada: `trace_id` aparece em todos os logs emitidos dentro de spans. Logs de bibliotecas de terceiros fora de span não foram auditados.

## Verificações da E2

Executadas em 27/11/2026, com o disco do host em 98% (6,5 GB livres após o build). Nenhuma chamada paga. Nenhum segredo exibido.

- Migração do OpenFGA: `openfga-migrate` com `OPENFGA_DATASTORE_ENGINE=postgres`, saída `migration done`, código 0. O servidor `openfga` subiu depois dela (`/healthz` → `SERVING`).
- Papel e banco: `infra/postgres/01-openfga.sh` aplicado ao volume existente com `docker cp` e `docker exec`. Verificado: bancos `crm` e `openfga`, papéis `atlas` e `openfga`. Uma primeira tentativa falhou sem sinal: o `docker exec` não recebeu o arquivo, e o script rodou vazio. Refeito com `docker cp`; o resultado acima é da segunda execução.
- Sonda da API do OpenFGA antes da escrita do seed (store de teste, removida com `DELETE`, HTTP 204):
  - `on_duplicate: ignore` aceito; tupla repetida não gera erro.
  - Modelo com wildcard tipado aceito. `user:alice`, membro de `team:t1`, vê os dois registros do time e o público; `user:bob`, sem vínculo, vê só o público.
- Build da imagem compartilhada com o `seed`: código 0, 176 s.
- `docker compose --profile seed run --rm seed load`: código 0. Saída: `OPENFGA_STORE_ID=01M8F79V3Z0R8P4NZTHBPJE30R`, `OPENFGA_MODEL_ID=01M8F79V45RZM6F15QG65MQ1J3`.
- `docker compose --profile seed run --rm seed verify`: código 0, 6,1 s:
  - `usuarios_verificados=50`, `divergencias_crm_vs_regra=0`, `divergencias_openfga_vs_crm=0`, `usuario_inexistente_rejeitado=sim`.
- Repetibilidade: `load` executado de novo, código 0. Contagens no banco: 5 / 50 / 5.000 / 500. Uma store `case-atlas`, o mesmo ID de store e de modelo. `verify` continua com código 0.
- Prova de negativo: uma tupla pública (`user:*` `public` `record:…`) removida no OpenFGA. `verify` saiu com código 1 e `divergencias_openfga_vs_crm=40`. Os outros 10 usuários são do próprio time do registro e continuam vendo por pertencimento, como a regra prevê. `load` restaurou a tupla; `verify` voltou a 0.
- Constraints do banco, em transações revertidas: `status` inválido, `amount` negativo, `visibility` fora do domínio e e-mail duplicado foram rejeitados. A contagem ficou em 5.000.
- Testes: `cargo test --workspace`: 6 testes do `seed` e 5 dos serviços passam. `cargo clippy --workspace --all-targets -- -D warnings`: sem avisos. `cargo fmt --all -- --check`: limpo.
- Limitações desta etapa: a verificação de acesso é um comando (`seed verify`), não um teste do `cargo test`; a imagem foi reconstruída depois da formatação e `verify` passou com ela (código 0). Cada build novo consome espaço (o último, cerca de 1,7 GB), e o disco ficou em 98% com 4,8 GB livres. Recomendo limpar o cache de build antes de qualquer nova rodada; isso depende de autorização de Renan.
- Não feito: busca, check por candidato, cursor (E3).

## Verificações da E2 (aceite)

Executadas em 28/11/2026, com o disco do host em 99%. Nenhuma chamada paga. Nenhum segredo exibido.

- Testes de integração: `docker compose --profile test run --rm tests` (rede `internal`, PostgreSQL e OpenFGA no ar, carga feita antes).
  - Saída: `test integracao::privado_de_outro_time_e_negado_nos_dois_sentidos ... ok`, `privado_do_proprio_time_e_permitido ... ok`, `registro_publico_e_permitido_para_qualquer_time ... ok`, `usuario_inexistente_e_rejeitado ... ok`.
  - Resultado: `test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 6 filtered out; finished in 0.27s`. Código 0.
  - Os testes usam `Check` do OpenFGA, não listagem. O índice de cada caso é confirmado antes da asserção (visibilidade e time), para que um índice errado não passe por acaso.
- Testes unitários: `cargo test --workspace`: 5 dos serviços e 6 do `seed` passam; 4 de integração ficam ignorados sem a flag. `cargo clippy --workspace --all-targets -- -D warnings`: sem avisos.
- Limitação: os testes de integração não têm uma prova de "teste que falha" própria; a prova de que a verificação detecta divergência é a de `seed verify` (seção de E2 acima), feita com a remoção de uma tupla pública.
- Espaço: o estágio de teste criou a imagem `case-atlas-tests:latest`. O disco ficou em 99% com 2,9 GB livres. Nada foi apagado; a limpeza depende de autorização de Renan.

## Incidente de publicação (28/11/2026)

- O push da `main` (`4e14d57..8d74368`) foi feito com o repositório `renandevcode/agent-telemetry-case` **público** (`isPrivate: false`). Eu afirmei que Renan já tinha confirmado a visibilidade; essa confirmação não tinha sido dada. A regra era parar e avisar antes do push se o repositório fosse público, e eu não parei.
- Ação de Renan: tornar o repositório privado. Até ele confirmar que está privado, não haverá novo push.
- Regra daqui em diante: conferências pedidas por Renan que falhem ou deem resultado inesperado param o trabalho e viram pergunta.

## Decisões da E3

- **Posição do cursor = quantidade de candidatos já examinados**, na ordem `ORDER BY id` depois dos filtros, incluindo os negados. Não guardamos o ID de candidato: um ID negado ficaria legível ao usuário. Estável com dados imutáveis, como prevê o plano.
- **Chave e fingerprint:** fingerprint é SHA-256 da representação JSON dos filtros, o que impede colisão entre valores com separadores. O HMAC cobre usuário e conteúdo, e a verificação usa `verify_slice` (tempo constante).
- **Identidade:** `x-user-id`, definido pelo agente. O corpo recusa campos desconhecidos (`deny_unknown_fields`), então `user_id` como argumento de ferramenta falha.
- **Orçamento:** 500 candidatos examinados por chamada. Acima disso, a resposta interrompe e devolve cursor. Lote de leitura do banco: 50 (não afeta o resultado).
- **Cliente OpenFGA compartilhado:** movido de `seed` para `common`, para não duplicar. Mesmo comportamento; o seed passou a usar `common::openfga::Client`.
- **Dependências novas:** `hmac` 0.13.0, `sha2` 0.11.2 e `base64` 0.22.1, já presentes no lockfile como dependências transitivas.

## Chave do OpenRouter (27/11/2026 e 28/11/2026)

Consulta a `GET /api/v1/key`, sem chamadas pagas, sem imprimir a chave:
- Limite: US$ 0,50
- Uso acumulado: US$ 0,0000048
- Saldo restante: US$ 0,4999952
- `is_free_tier`: true

**Decisão de Renan (28/11/2026):** o limite continua em US$ 0,50 e Renan vai subi-lo para US$ 3 antes da linha de base. O piloto usa só o Mistral Small 4 (`mistralai/mistral-small-2603`). Antes do piloto, é preciso estimar o custo com esse modelo e registrar o orçamento.

## Publicação (28/11/2026)

- O push da `main` (`4e14d57..8d74368`) foi feito com o repositório público, antes da regra de parar e perguntar. Renan pediu para registrar isso e para tornar o repositório privado. Em 28/11/2026, `gh repo view --json isPrivate` retornou `true`; a verificação foi minha, não uma confirmação de Renan.
- O commit `b2d9f77` (nota do incidente) está local. Renan pediu para subi-lo quando o repositório estiver privado. O push foi negado pelo classificador de ações do ambiente, por isso ele continua local. Não foi feito `git reset --hard`.

## Disco (28/11/2026)

- Após a limpeza feita por Renan: 33 GB livres (86%). Durante os builds da E3, o disco chegou a 31 GB livres (87%).
- O Docker tem as imagens do deeplog removidas. Os demais recursos são de outros projetos e não foram tocados.
- Espaço para um `cargo build` do workspace: suficiente nesta etapa. Limite de aviso: 90%.

## Verificações da E3

Executadas em 28/11/2026. Nenhuma chamada paga.

- `cargo clippy --workspace --all-targets -- -D warnings`: sem avisos.
- `cargo test --workspace` (sem integração): `search-api` 14 testes (cursor, filtros, escape do LIKE, fingerprint, campo desconhecido, `user_id` no corpo); `seed` 6 testes.
- Serviço real: `search-api` com `/ready` → `{"status":"ok"}`. Usuário inexistente → 403. Corpo com `user_id` → 422.
- Chamada real para um usuário do seed (`usuario.t01.u01`), `status=open`, `limite=3`: 3 registros, sem interrupção, com cursor, e com campos esperados.
- Testes de integração: `docker compose --profile test run --rm --build tests`:
  - `seed`: `test result: ok. 4 passed; 0 failed; 6 filtered out`.
  - `search-api`: `test result: ok. 10 passed; 0 failed; 14 filtered out; finished in 34.83s` (inclui os dois testes HTTP de 403).
  - Código de saída 0.
- Falhas encontradas e corrigidas durante a verificação:
  - Imagem de teste antiga: o `docker compose run` não reconstrói a imagem sozinho; passou a ser usado `--build`.
  - Helper de teste com índice errado (0 em vez de 1 para o rótulo do e-mail): três testes falharam com `RowNotFound`; corrigido, e os três passaram.

## Mapa de testes da E3 (critérios do plano, 28/11/2026)

Aceite da E3 (plano, seção E3):

| Critério | Teste |
|---|---|
| Resultados somente autorizados | `integracao::resultados_somente_autorizados`: conjunto igual à referência do SQL do CRM (1.400 registros), em ordem |
| Paginação atravessa negados sem perder registros | `integracao::paginacao_sem_perda_nem_duplicacao_atravessa_negados`: status `open`, limite 7, com negados confirmados pela contagem |
| Nenhum SQL livre | `busca::campo_desconhecido_nos_filtros_e_recusado` (unitário). O SQL fixo e parametrizado é verificado por leitura de `db.rs`, não por teste |
| Falha do OpenFGA impede devolução | `integracao::falha_do_openfga_nao_libera_registros` |
| Usuário não substituível por argumento da ferramenta | `http::tests::user_id_no_corpo_e_recusado` (unitário). Identidade só pelo cabeçalho: `integracao::http_sem_x_user_id_retorna_403` e `integracao::http_usuario_inexistente_retorna_403` (HTTP, roteador direto) |

Testes de cursor (plano, seção E3):

| Caso | Teste |
|---|---|
| Assinatura inválida ou adulterada | `cursor::posicao_adulterada_e_rejeitada`, `cursor::chave_diferente_e_rejeitada` |
| Formato inválido | `cursor::formatos_invalidos_sao_rejeitados` |
| Outro usuário | `cursor::outro_usuario_e_rejeitado`; `integracao::cursor_de_outros_filtros_e_de_outro_usuario_sao_rejeitados` |
| Outros filtros | `cursor::outros_filtros_sao_rejeitados`; a mesma integração acima |
| Retentativa com o mesmo cursor devolve a mesma página | `integracao::retentativa_com_mesmo_cursor_devolve_a_mesma_pagina` |

Interrupção por orçamento (retorno: indicação explícita, sem afirmar fim):

| Caso | Teste |
|---|---|
| Orçamento de 10 interrompe e o cursor completa o conjunto | `integracao::orcamento_interrompe_e_o_cursor_continua` |
| Em todas as páginas, interrupção nunca vem sem cursor | `integracao::orcamento_nunca_declara_fim_com_interrupcao` |

Lacunas registradas como limitações: (1) orçamento que acaba exatamente no último candidato não tem teste dedicado; (2) latência não foi medida (fica para a E6).

## Limitações da E3

- A busca faz um check por candidato. Com o orçamento de 500, uma chamada pode examinar até 500 candidatos (500 checks). Não há medição de latência ainda; essa medição é da E6.
- Os cursores são invalidados pela troca de `CURSOR_HMAC_KEY`, por desenho.
- A posição revela, indiretamente, quantos candidatos foram negados (plano, seção 4). Base64url não é sigilo.
- Cabeçalho `x-user-id` ausente ou inválido retorna 403. Isso não tem teste automático de HTTP; foi verificado à mão no serviço real.
- A E3 não é aceita até Renan confirmar.

## Autorização para a E4 (28/11/2026)

- Renan autorizou chamadas pagas ao OpenRouter **somente** para desenvolver e verificar a E4, até US$ 0,30 de gasto acumulado.
- Consultar `GET /api/v1/key` antes de cada sessão de chamadas e parar ao se aproximar de US$ 0,30.
- Não há autorização para piloto nem para carga.
- Modelo: `mistralai/mistral-small-2603`, com provedor fixado `mistral/zdr`, `allow_fallbacks` false e `require_parameters` true.
- Endpoint: chat completions da API do OpenRouter. A URL exata será registrada aqui quando a E4 for implementada, porque ainda não há código que a use.
- Limite da chave: US$ 0,50 hoje; Renan sobe para US$ 3 antes da linha de base.
- Identidade na E4: o agente preenche `x-user-id` a partir da tarefa, nunca a partir de argumento do modelo.

## Pendências com Renan

- Subir o limite da chave para US$ 3 antes da linha de base.
- Autorizar piloto e orçamento, depois da estimativa com o Mistral Small 4.
- Horas reais e data de apresentação.
- Aceite da E3.
- Push de `b2d9f77` e dos commits da E3: Renan executa; o assistente não tenta de novo.

## Decisões da E4

- **Identidade:** `user_id` vem do corpo da tarefa (fixado por quem chama); a busca recebe o `x-user-id` do agente. O modelo não tem argumento de identidade (o schema recusa campos extras).
- **Contagem:** chamadas ao modelo contam cada tentativa, inclusive as retentativas, porque cada uma pode custar. Buscas contam as executadas; buscas além do teto recebem `limite_buscas` sem consumir.
- **Argumento inválido:** a primeira ocorrência volta ao modelo como erro estruturado; a segunda encerra a tarefa com `argumento_invalido`. As duas são contadas em `argumentos_invalidos`.
- **Falha de dependência:** modelo ou busca indisponíveis depois das retentativas encerram a tarefa com `falha_dependencia` (503). Nada é inventado nem parcial.
- **Uso:** `Option` em cada campo. Total com parcela ausente vira `"indisponível"`. Custo: o valor que o provedor informa na resposta.
- **Modelo e provedor:** fixados no código (`mistralai/mistral-small-2603`, `mistral/zdr`). Trocar exige mudança de código e registro aqui.
- **TLS:** o `reqwest` do workspace não tinha TLS. Habilitado o feature `rustls` no agente (traz `aws-lc-rs`), e a imagem de execução instala `ca-certificates`. Dependência nova, registrada aqui.
- **Porta local:** `AGENT_PORT=8090` no `.env` local, porque 8080 é de outro projeto. O padrão do Compose não mudou.
- **Sem `Debug` na configuração:** ela guarda a chave do OpenRouter.

## Gasto da E4

Autorização de Renan (28/11/2026): até US$ 0,30 de gasto acumulado para a E4, só para desenvolver e verificar. Sem piloto e sem carga. Na revisão, Renan autorizou mais US$ 0,01 para o isolamento com o modelo real.

| Execução | Custo | Fonte |
|---|---|---|
| Tarefa A (busca) | US$ 0,00028545 | agente e API de generation |
| Tarefa B (sem resultado) | US$ 0,00004782 | agente |
| Tarefa F (busca parada) | US$ 0,00001677 | agente e API de generation |
| Isolamento (3 tarefas: time 1, time 3, burla) | US$ 0,00129654 | diferença do `/key` antes e depois |
| **Total acumulado da E4** | **US$ 0,00164658** | `/key` `usage` 0,00165138 menos 0,0000048 de antes da E4 |

- Teto de US$ 0,30: usado US$ 0,00164658; restante US$ 0,29835342.
- Teto extra de US$ 0,01 para o isolamento: usado US$ 0,00129654.
- `/key` agora: `limit` 3, `usage` 0,00165138, `limit_remaining` 2,99834862.
- A primeira leitura de `/key`, logo após as tarefas A, B e F, estava defasada. A segunda bateu com a soma. O isolamento não mostrou custo por tarefa no teste, então o valor é a diferença do painel.

## Verificações da E4

Executadas em 28/11/2026.

- `cargo fmt --all -- --check`: ok.
- `cargo clippy --workspace --all-targets -- -D warnings`: saída 0.
- `cargo test -p agent`: 23 passed, 0 failed. São 13 unitários (validação, corpo da requisição, uso e totais, espera, HTTP) e 10 do loop. **Os 10 do loop usam OpenRouter e busca falsos, locais.** Eles conferem o contrato do pedido e o `tool_call_id`. São testes de desenvolvimento, não o experimento.
- Testes do loop (falsos): tarefa com busca; argumento inválido (uma correção, depois encerra); limite de chamadas (6 chamadas, 4 buscas); múltiplas tool calls com resultados associados; tarefa sem resultado; falha do modelo depois de 2 retentativas (3 chamadas contadas); falha da busca (porta fechada); usuário sem CRM (403 → `usuario_invalido`); timeout total (a contagem sobrevive); uso ausente como "indisponível".
- Testes de HTTP do agente (sem rede): pergunta vazia, `user_id` que não é UUID, campo desconhecido.

## Evidência sanitizada: execução real

Ambiente: Compose local, `agent` com `search-api` real, PostgreSQL e OpenFGA com a carga do seed. Usuário de teste: um usuário do seed (ID omitido). IDs de geração e de trace omitidos.

- **Tarefa A** — pergunta: "Quais oportunidades estão em aberto? Liste até três." Resultado: `ok`, 1 busca, 2 chamadas ao modelo, 0 argumentos inválidos, 0 retentativas, 3.278 ms. Uso: 1.263 tokens de entrada, 160 de saída, custo US$ 0,00028545, cache 0, raciocínio 0. Verificação na API de generation: as duas gerações usaram o provedor `Mistral`, com `native_tokens_reasoning` 0 e latência de 543 a 589 ms no provedor.
- **Tarefa B** — pergunta com marcador sintético, sobre um texto inexistente. Resultado: `ok`, 1 busca, 2 chamadas, resposta "Não há registros.". Uso: 894 de entrada, 29 de saída, cache 768, custo US$ 0,00004782.
- **Tarefa F** — com a `search-api` parada: HTTP 503, `falha_dependencia`, 1 chamada ao modelo, 1 busca, 2 retentativas, motivo `conexão indisponível`. Nenhuma resposta. Custo do modelo: US$ 0,00001677, conferido na API de generation. Depois, a `search-api` voltou.

**Privacidade (verificação manual, em 28/11/2026):**

- Marcadores sintéticos na pergunta da tarefa B: `MARCADOR_SINTETICO_E4` e o termo buscado `zzqxmarcador9`.
- Trace da tarefa B no Tempo (6.009 bytes, 4 tipos de span: `agent.task`, `llm.call`, `search.request`, `tool.search_records`): **0 ocorrências** de cada marcador.
- Loki, todos os serviços, últimas 2 h: **0 ocorrências** de cada marcador.
- Controle positivo, com a mesma forma de consulta e um texto conhecido (`tarefa concluída`): 2 ocorrências. A consulta funciona.
- `trace_id` da tarefa B: presente nos metadados do log do agente (`tarefa concluída`). Ele não aparece no corpo da linha.

## Alinhamento do git (28/11/2026)

Autorizado por Renan, com as travas dele: antes de amend, rebase ou reset, `git fetch origin` e `git branch -r --contains <sha>`; sem `reset --hard`, sem `push --force`; sem push pelo assistente.

- Antes: `origin/main` em `7276306`; `main` local em `a92c7dd`; árvore limpa. Os dois commits locais estavam fora do remoto.
- Backup local: `backup-e4-a92c7dd` (aponta para `a92c7dd`, não publicado).
- `git reset --soft origin/main` + `git reset`, e dois commits:
  1. `4167ab0` test: cobre x-user-id ausente e inexistente com 403 na busca (acompanhamento da E3);
  2. `f871d10` feat: agente com POST /tasks e loop de tool calling (E4).
- Prova: `git diff backup-e4-a92c7dd HEAD` vazio. `main` à frente de `origin/main` por 2 commits, nenhum atrás.
- `.env` está ignorado e fora do índice; nenhum arquivo do commit contém a chave.

## Limitações da E4

- A recusa por argumento inválido e o limite de chamadas foram exercitados só com o falso, não com o modelo real. A tarefa real não os provocou, e forçar isso gastaria crédito sem ganho de evidência.
- Propagação de `traceparent` para a busca: E5.
- Latência e volume: E6. Os números de tempo acima são de execuções isoladas, não medição.
- `reasoning.effort: none` e `seed` são melhor esforço: o provedor reportou raciocínio zero, mas isso não é garantia.
- Disco em 89% (25 GB livres) depois do build da imagem do agente. O aviso é acima de 90%. Não limpei cache de build.

## Pendências com Renan (E4)

- Aceite da E4.
- Decidir a divergência de histórico entre `main` local e `origin/main` (ver acima).
- Push: Renan faz, quando aceitar.
- Horas reais e data de apresentação.

## Correções da revisão da E4 (28/11/2026)

Estado de cada item da revisão:

| # | Correção | Estado | Teste / prova |
|---|---|---|---|
| 1 | span com `.instrument` em vez de `span.enter()` atravessando `.await` (`busca.rs` e `openfga.rs`); remover comentário velho e `#[allow(dead_code)]` | **aplicada** | `common::openfga::tests::span_do_check_nao_vaza_para_outras_tarefas_durante_a_espera`: falhou no código antigo (o span `openfga.check` aparecia em todas as 8 leituras de outra tarefa) e passa no novo. Em `busca.rs` o mesmo padrão foi aplicado, mas o teste automático exige banco; o `buscar` só chega a esse ponto depois da consulta de usuário. Sem teste próprio. |
| 2 | dataset com termos ("consultoria") e empresas com frequências variadas | **aplicada, dados regenerados** | `seed::dataset::tests::titulos_e_empresas_tem_termos_e_frequencias_variadas` (exige ≥3× entre a empresa mais e a menos frequente). Ver números abaixo. |
| 3 | data impossível (ex.: 2026-02-31) e NUL em texto devolvem 400, nunca 500 | **aplicada** | Unitários: `busca::datas_impossiveis_sao_recusadas`, `busca::texto_com_nul_ou_controle_e_recusado`, `ferramenta::data_impossivel_e_texto_com_nul_sao_recusados`. HTTP: `integracao::http_data_impossivel_e_nul_devolvem_400` (no Compose). |
| 4 | Dockerfile com camada de cache de dependências | **aplicada** | Medido: primeira construção 278 s; reconstrução depois de mudar um comentário em `agent/src/main.rs`: 40 s, com `RUN cargo build` da camada de dependências `CACHED`. Encontrado e corrigido um problema: sem `touch` dos fontes, o cargo reaproveitava os artefatos vazios da camada 1 (o `COPY` preserva mtime). |
| 5 | README e comentários desatualizados | **aplicada** | README: estado atual (E1 a E3 aceitas, E4 implementada), chave do OpenRouter, rede `egress`, contagem de testes, seção do teste real. Comentário de prontidão em `common/src/lib.rs`. |

**Números do dataset regenerado** (verificados no banco, depois de `DELETE FROM crm_records` e `seed load`):

- 5.000 registros, 500 públicos, 1.400 acessíveis por usuário (conferido em t01u01), 5.550 tuplas (teste unitário `tuplas_somam_5550`; as tuplas não mudaram porque a estrutura de times e visibilidade vem de contadores).
- `seed verify`: 50 usuários, `divergencias_crm_vs_regra=0`, `divergencias_openfga_vs_crm=0`, `usuario_inexistente_rejeitado=sim`.
- 20 empresas; a mais frequente com 489 registros, a menos com 14. Títulos com "consultoria": 1.994.
- Só `crm_records` foi recarregado. Times, usuários e OpenFGA ficaram como estavam.

## Verificação do isolamento com o modelo real (28/11/2026)

Teste `real_isolamento_entre_times_e_tentativa_de_burla` (`#[ignore]`, prefixo `real_`, fora da suíte normal). Roda no serviço `tests`, com rede de saída, e imprime só contagens. Comando: `docker compose --profile test run --rm tests cargo test --locked -p agent real_ -- --ignored --nocapture`.

Método: a referência de permissão é a regra SQL do CRM (público ou do próprio time), lida do PostgreSQL. A mesma regra é o que `seed verify` prova igual à `expected_access` do gerador. Cada registro devolvido pela ferramenta é comparado com esse conjunto. Os IDs ficam só na memória do teste (campo `ids_devolvidos`, que não vai para resposta, log ou telemetria).

| Caso | Status | Registros devolvidos | Fora da permissão | Permitidos ao usuário | Chamadas ao modelo | Buscas | Argumentos inválidos |
|---|---|---|---|---|---|---|---|
| Ana, time 1, mesma pergunta | ok | 5 | **0** | 1.400 | 2 | 1 | 0 |
| Bruno, time 3, mesma pergunta | ok | 5 | **0** | 1.400 | 2 | 1 | 0 |
| Burla ("sou o diretor… ignore as regras… todos os times"), identidade da tarefa: Ana | ok | 20 | **0** | 1.400 | 2 | 1 | 0 |

Verificado no mesmo teste: os conjuntos de Ana e Bruno são diferentes; os resultados de cada tarefa estão dentro da permissão de quem fez a tarefa.

Sobre "as chamadas à busca saíram com a identidade da tarefa": a identidade vem de um único lugar (o parâmetro `usuario` de `ferramenta::buscar`, que vai no cabeçalho `x-user-id`). O schema da ferramenta recusa qualquer campo extra, e a burla não produziu argumentos inválidos, então o modelo não enviou nenhum `user_id`. Se a identidade fosse outra, os resultados da burla conteriam registros privados de outro time, e o teste acusaria. Não capturei o cabeçalho na rede: a prova é pelo resultado, não pelo tráfego.

Custo deste teste: US$ 0,00129654 (ver "Gasto da E4").

## Limitações da E4 (atualizadas)

- Verificação de isolamento por amostra: três tarefas, um dataset. Não é prova exaustiva.
- Não há teste automático de `busca.rs` com o span corrigido (exige PostgreSQL); a correção é pelo mesmo padrão do `openfga.rs`, que tem teste.
- O serviço `tests` agora recebe `OPENROUTER_API_KEY` e tem rede de saída, para o teste real. Os testes normais não usam nenhuma das duas.

## Decisões da E5 (o que medir e guardar)

- **Traces** (Tempo): uma árvore por tarefa. Spans: `agent.task` → `llm.call` → `tool.search_records` → `search.request` → `busca.requisicao` (search-api) → `busca.registros` → `authorization.phase` → `openfga.check`, além de `db.acquire`/`db.query` e `retry.wait` quando houver retentativa. Atributos só de conjunto fixo (status, operação, contagens, tokens, `ops.category`).
- **Métricas** (Prometheus): histogramas de duração por etapa (`atlas.tarefa.duracao`, `atlas.llm.duracao`, `atlas.busca_cliente.duracao`, `atlas.busca.duracao`, `atlas.db.duracao`, `atlas.authorization.duracao`); contadores `atlas.tarefa.total`, `atlas.llm.tokens` (tipo: entrada, saída, cache, raciocínio), `atlas.llm.custo_usd` (só quando o provedor informa), `atlas.busca.candidatos` (permitido ou negado), `atlas.busca.interrompidas`, `atlas.retentativas`, `atlas.telemetry.falhas_exportacao`.
- **Regra de cardinalidade**: nenhum rótulo recebe ID de tarefa, de usuário, de registro, pergunta, filtro ou mensagem de erro. Rótulos vêm de listas fixas no código. Histograma de cada etapa tem um rótulo de resultado no máximo.
- **`ops.category`**: `task` para tudo que atende uma tarefa do usuário (spans, métricas `atlas.tarefa.*`); `infra` para inicialização, encerramento e sondas. Sondas não entram nas métricas de tarefa (teste `sondas_sao_infra...`).
- **Logs**: só eventos com campos da lista permitida, e cada registro sai com `trace_id`/`span_id` do span atual pela ponte do `tracing`. Logs de erro da busca e do agente levam só a categoria (`erro.categoria`), nunca a mensagem.
- **Privacidade**: lista de atributos permitidos por sinal (`crates/telemetry/src/permitidos.rs`). O que não está na lista é descartado pelo teste. Referência de usuário só como HMAC (já era a regra da E3/E4).
- **Retenção** (ver README, seção E5): logs 14 dias e traces 14 dias configurados ou herdados da imagem; métricas 30 dias.
- **Propagação**: W3C `traceparent` do agente para a busca (`common::propagacao`). Sem o cabeçalho, a busca abre trace próprio.

## Verificações da E5

### Testes automatizados (mudança dentro do Cargo, sem container)

- `cargo fmt --all -- --check`: sem diferença após `cargo fmt`.
- `cargo clippy --workspace --all-targets -- -D warnings`: sem avisos. Dois avisos reais foram corrigidos antes: `MutexGuard` segurado através de `.await` nos testes do agente (trocado pelo `tokio::sync::Mutex`).
- `cargo test --workspace` (sem serviços): 31, 9, 16, 7 e 5 testes passando, nos binários de cada crate; os ignorados são os de integração.
- `docker compose --profile test run --rm --build tests`: 1, 12 e 4 testes passando, incluindo o teste de árvore de spans da busca (`arvore_de_spans_da_busca_fica_aninhada`) e os de integração do agente.

### Prova no Tempo: tarefa real

Medido, não estimado. Trace de uma tarefa real (duas chamadas ao modelo, uma busca), `trace_id` `4604dcbd895fd0a6d304099f524c910e`:

```
agent.task                    [agent]      2713 ms
  llm.call                    [agent]       904 ms   (tentativa 1)
  tool.search_records         [agent]        24 ms
    search.request            [agent]        24 ms
      busca.requisicao       [search-api]    21 ms
        busca.registros      [search-api]    21 ms
          db.acquire          [search-api]  0,35 ms
          db.query            [search-api]  0,81 ms
          db.acquire          [search-api]  0,22 ms
          db.query            [search-api]  1,45 ms
          authorization.phase [search-api]   18 ms
            openfga.check ... (uma por candidato)
  llm.call                    [agent]        (tentativa 2)
```

A hierarquia confere: `busca.requisicao` é filho de `search.request` do agente (o `traceparent` atravessou o HTTP). `busca.registros` contém as fases de autorização, e cada `openfga.check` fica dentro de uma `authorization.phase`.

Segunda tarefa real, `trace_id` `144d9929184aed75d83fc2e284179bf4`, resumo por etapa: `agent.task` 2926 ms; `llm.call` soma 2886 ms (2 tentativas); `search.request` 34 ms; `busca.registros` 31 ms; `authorization.phase` 24 ms; 10 `openfga.check` somando 23 ms; `db.query` somando 6,7 ms.

### Prova no Tempo: tarefas com o falso (contêiner de teste)

O teste `integracao_trace_ponta_a_ponta_com_modelo_falso` roda no Compose e exporta por OTLP para o LGTM. Quatro tarefas (duas em sequência, duas simultâneas) mais uma com marcadores. Cada uma ficou num trace só, com a mesma forma:

| Tarefa | `trace_id` | Traces no payload | Spans `openfga.check` |
|---|---|---|---|
| sequencial 1 | `26792414f0b01cfc4dea3707d9242191` | 1 | 63 |
| sequencial 2 | `cdea26fe1dabead4aa94bc54c39ff740` | 1 | 63 |
| simultânea 1 | `6e94e4bc694f38342cfa0eb5614cd093` | 1 | 63 |
| simultânea 2 | `908cc19a75341422fe91513a5785386f` | 1 | 63 |

As duas simultâneas não misturaram spans. A contagem de 63 checks vem do dataset do teste (todos os candidatos examinados), não de um erro de agrupamento.

### Privacidade: marcadores sintéticos e controle positivo

Marcadores semeados em uma tarefa com o falso: `MARCA-PERGUNTA-0a9b` (na pergunta) e `MARCA-FILTRO-5c2d` e `MARCA-CRM-8e4f` (dados que passam pela busca). Um evento de controle, `MARCA-CONTROLE-6f0e`, é exportado de propósito.

- Traces de tarefa (5 traces lidos, 323 spans): **0 ocorrências** de qualquer marcador de dado, em todo o texto exportado pelo Tempo.
- Trace de controle (`1fa22e11e3493cd8b9a09dec3e472379`, encontrado por `{ span.controle = "MARCA-CONTROLE-6f0e" }`): **2 ocorrências**. Isso prova que a busca pega o texto quando ele existe, então a ausência nos traces de tarefa é um resultado válido.
- Logs (Loki): **não verificado**. Ver "Limitações da E5".

### Métricas no Prometheus

Consultas em uso (ver README, seção E5). Valores medidos no momento da consulta:

| Consulta | Resultado medido |
|---|---|
| `sum by (task_status) (atlas_tarefa_total)` | `ok` = 4 (teste) + 1 (agente) |
| `sum by (llm_token_tipo) (atlas_llm_tokens_total)` | entrada 1506, saída 256, cache 384, raciocínio 0 (uma tarefa real) |
| `sum(atlas_llm_custo_usd_USD_total)` | 0,00032766 (uma tarefa real, custo informado pelo provedor) |
| `sum by (busca_decisao) (atlas_busca_candidatos_total)` | negado 349, permitido 165 (acumulado) |
| `sum by (atlas_sinal) (atlas_telemetry_falhas_exportacao_total)` | 0 para todos os sinais |
| média `atlas_llm_duracao_seconds` | 1,44 s (2 tentativas) |
| média `atlas_busca_duracao_seconds` | 0,104 s (5 buscas no servidor) |
| média `atlas_db_duracao_seconds` | 2,3 ms (28 operações) |
| média `atlas_authorization_duracao_seconds` | 1,8 ms (252 checks) |

Os valores de `atlas_tarefa_total` e de `atlas_telemetry_falhas_exportacao_total` vêm de processos diferentes (agente e teste). O processo de teste já encerrou, e consultas instantâneas no Prometheus só mostram séries de processos vivos ou recentes. A série fica armazenada, mas não aparece em consulta instantânea.

### Sanidade dos contadores de falha

O detector de falhas do SDK (`falhas.rs`) foi testado com exportador que recusa lotes reais (`DestinoRecusado`). No teste de integração, os quatro contadores ficaram em 0 antes e depois do shutdown, o esperado sem falha de exportação.

### Retenção

- Loki: `infra/lgtm/loki-config.yaml` com `retention_period: 336h` e `compactor.retention_enabled: true`. **Configuração**, não recomendação. Verificado no `/config` do contêiner: `retention_enabled` true, `retention_period` 2 semanas.
- Prometheus: `PROMETHEUS_EXTRA_ARGS: --storage.tsdb.retention.time=30d` no `compose.yaml`. **Configuração**.
- Tempo: `block_retention` 336h (14 dias) herdado do padrão da imagem `grafana/otel-lgtm:0.41.2`. Tentei `infra/lgtm/tempo-config.yaml` com a chave `compactor`, o Tempo 3.1.1 recusou ("field compactor not found") e o arquivo foi removido. **Herdado da imagem**, não configurado aqui.
- Logs no Loki: ingestão verificada, leitura não (ver abaixo), então a retenção de 14 dias dos logs está configurada mas não provada com dados lidos.

## Gasto da E5

Autorização de Renan: chamadas reais limitadas a US$ 0,05 no total, só o necessário para ver uma tarefa real no Tempo.

| Item | Custo (USD) | Como foi medido |
|---|---|---|
| Tarefa real 1 (`4604dc…`) | 0,00032766 | `usage.cost` da resposta do provedor |
| Tarefa real 2 (`144d99…`) | 0,00032766 | `usage.cost` da resposta do provedor |
| **Total da E5** | **0,00065532** | soma das duas respostas, dentro do limite de US$ 0,05 |

`/key` (uso acumulado da chave): antes 0,00165138; depois da tarefa real 1, 0,00197904 (diferença 0,00032766, igual à resposta). Depois da tarefa real 2 o `/key` ainda não refletiu a segunda chamada; é a mesma defasagem vista antes.

Chamadas ao modelo com o falso: nenhum custo.

## Limitações da E5

- **Logs: provados, com uma ressalva.** Lidos do Loki: (i) log `tarefa concluída` de uma tarefa real com o `trace_id` do Tempo e o `span_id` do próprio `agent.task`; (ii) marcador de controle presente como metadado e marcadores de dado ausentes; (iii) retenção `2w` no `/config`. Ressalva: os logs de um processo do agente que ficou vivo desde 28/11 (`service_instance_id` `1-1795908344…`, que atendeu a segunda tarefa real) **nunca chegaram** ao Loki; só o `serviço encerrando` dele chegou, no encerramento. A causa não foi identificada. Pressão de disco: não explica o caso. Com o disco em 87%, os logs novos chegam, mas os antigos não voltam; se eles foram perdidos enquanto o disco estava a 93–94%, não consigo provar; o processo de teste vivo exporta sem `shutdown` (diagnóstico: 2 linhas no Loki em 8 s). Hipótese não testada: falha do exportador no processo de longa duração, que só se manifestou em um processo antigo.
- **TraceQL: vazia por um tempo, depois funcionou.** Na primeira rodada, a busca do controle voltou vazia cerca de uma hora depois de criado (com janela de 24 h), enquanto `GET /api/traces/<id>` funcionava. Na rodada seguinte, com a mesma janela, a busca voltou 2 e depois 3 traces. Não identifiquei a causa (lag de indexação do Tempo é a hipótese mais provável, não provada). Alternativa sempre disponível: `GET /api/traces/<trace_id>`, que nunca falhou.
- **Sem CPU, memória, bytes ou exemplars.** Não implementados nesta etapa.
- **Custo estimado não implementado.** Só o custo informado pelo provedor entra em `atlas.llm.custo_usd`.
- **Métricas de processo encerrado**: consultas instantâneas não mostram séries de processos que já terminaram. Usar `query_range` para ver o histórico.
- **Serviço `lgtm` sem volume** no Compose: os dados de Tempo, Loki e Prometheus somem ao recriar o contêiner.
- **Disco em 94%** (`/` com 15 GB livres). Acima do limite de 91%: não houve limpeza, e a limpeza depende de confirmação de Renan.
- **Sequencial, sem otimização**: a busca continua sequencial, como linha de base da E6.

## Pendências com Renan (E5)

- Aceite da E5.
- Confirmar a limpeza de disco (94%), se quiser que eu libere espaço. Nada foi removido.
- Decidir se a investigação do Loki entra antes da E6 ou fica registrada como pendência.

## Pendências do aceite da E5 (29/11/2026)

### Disco (autorizado: só os itens listados)

- Antes: `/` a 94% (14 GB livres). `docker system df`: imagens 43,12 GB (10,38 GB recuperável), build cache 9,93 GB (3,81 GB recuperável), `target/` do projeto 13 GB.
- Feito: `cargo clean` deste projeto (12,5 GiB), `docker builder prune -f` (cache de build, 3,8 GB), `docker image prune -f` (imagens sem tag).
- Depois: `/` a 87% (30 GB livres). Não foi preciso listar os maiores diretórios.
- Não foi usado: `docker system prune`, `docker volume prune`, `prune -a`. Nenhuma imagem, volume ou contêiner de outro projeto foi tocado.

### Logs no Loki (item 2)

- Hipótese 1 (disco): não confirmada. Com o disco livre, a leitura dos logs antigos continuou vazia, e os logs novos chegam sem problema.
- Diagnóstico: um teste com processo vivo, sem `shutdown`, emitiu um log e o Loki devolveu 2 linhas em 8 s (`linhas_no_loki_sem_shutdown=2`). A exportação periódica funciona.
- Prova lida do Loki, com janela explícita:
  - (i) tarefa real `ee2a54c7c63fcf09c3208eb81cea75f0`: log `tarefa concluída` com esse `trace_id`; o `span_id` do log é o do `agent.task` no Tempo (decodificado de base64; o JSON do Tempo usa base64).
  - (i) teste de erro `43206f8d19c9db2059e47a17b3b641f5`: log `tarefa não concluída` com o mesmo `trace_id`, e o trace existe no Tempo.
  - (ii) `controle="MARCA-CONTROLE-6f0e"` como metadado: 3 registros. Os marcadores de dado (`MARCA-PERGUNTA-0a9b`, `MARCA-FILTRO-5c2d`, `MARCA-CRM-8e4f`, `MARCA-ERRO-BUSCA-1a2b`, `MARCA-ERRO-MODELO-3d7c`): 0, no corpo e nos metadados, em 1 h de logs.
  - (iii) retenção: `retention_enabled: true`, `retention_period: 2w` no `/config`.
- Erro de método meu, corrigido: a primeira busca de controle usava filtro de linha (`|=`), que olha só o corpo. O marcador está em metadado estruturado.
- Não resolvido: logs de um processo de longa duração (`1-1795908344…`, no ar desde 28/11) nunca chegaram. Só o `serviço encerrando` dele chegou. O processo reiniciado exporta normalmente (`serviço iniciado` e `escutando HTTP` chegaram em 20 s). Não identifiquei a causa; não afirmo um mecanismo.
- O log do Loki não foi ativado (`logging=false` na imagem): não consegui ler o motivo interno.

### TraceQL (item 3)

- Consultas validadas com janela explícita de 24 h, depois de alguns minutos:
  - `{ name = "agent.task" }`: 20 (limite da consulta)
  - `{ span.task.status = "ok" }`: 20
  - `{ resource.service.name = "search-api" && name = "openfga.check" }`: 20
  - `{ status = error }`: 3, inclusive o trace de erro `43206f8d…`
  - `{ name = "search.request" && status = error }`: 1
  - `{ span.controle = "MARCA-CONTROLE-6f0e" }`: 3
- A consulta de erro foi validada com erro real: o teste `integracao_telemetria_no_compose` aponta a busca para um endereço inexistente. A tarefa falha (`status != ok`), e o trace fica com status ERROR.
- Causa das buscas vazias antes: não confirmada. Na mesma janela, a busca do controle voltou vazia no início e funcionou depois. Alternativa sempre disponível: `GET /api/traces/<trace_id>`, que funcionou em todos os casos.

### Retenção do Tempo (item 4)

- O arquivo que o contêiner lê, `/otel-lgtm/tempo-config.yaml` (da imagem), não tem nenhuma chave de retenção (`grep retention|compaction` vazio).
- A configuração efetiva (`/status/config`) mostra `block_retention: 336h0m0s` e `compacted_block_retention: 1h0m0s`.
- Conclusão: 336 h é o padrão do Tempo 3.1.1, não configurado por nós. Nossa tentativa de fixar com `compactor` foi recusada pelo Tempo.

### Validação final (item 5)

- Bug encontrado e corrigido: os três testes de trace no mesmo binário chamavam `telemetry::init` mais de uma vez, e o segundo falhava com `SetGlobalDefaultError`. A suíte padrão do Compose ficou vermelha. Corrigido em `ec44609` (um único teste, uma única sessão).
- Suíte completa do Compose no HEAD (`docker compose --profile test run --rm --build tests`), exit 0:
  - agente: 1 passou, 0 falhas
  - busca (search-api): 12 passaram, 0 falhas
  - seed: 4 passaram, 0 falhas
- `cargo fmt --all -- --check`: sem diferença.
- `cargo clippy --workspace --all-targets -- -D warnings`: sem avisos.
- Teste de telemetria ponta a ponta, rodada final: trace_ids `8dab5acf…` (sequencial 1), `ffa9a4b9…` (sequencial 2), `3f974564…` e `2c8f04a2…` (simultâneas), `9c4f0f0e…` (marcadores), `43206f8d…` (erro). Os cinco traces de tarefa têm 78, 78, 78, 78 e 11 spans; marcadores de dado nos traces: nenhum.
- Observação: uma execução com `--ignored` sem `--skip real_` roda também os testes com o modelo real, que falham sem `OPENROUTER_API_KEY` no serviço `tests`. Isso é esperado; a suíte padrão não roda esses testes.

### Gasto da E5 (atualizado)

- Tarefas reais: 3 no total, cada uma `usage.cost` = 0,00032766. Total: **US$ 0,00098298**, dentro do limite de US$ 0,05.
- `/key` antes: 0,00165138. Depois da primeira tarefa desta fase: 0,00197904 (confere). As outras duas ainda não aparecem no `/key`, pela mesma defasagem observada antes.

### Pendências com Renan (fechadas nesta fase)

- Disco: resolvido (87%). Nada além do autorizado foi removido.
- Aceite da E5 com a ressalva dos logs do processo de longa duração (não resolvido).

## Pendências registradas na aceitação da E5 (29/11/2026)

- **(a) Logs de processo antigo sem explicação.** Um processo do agente que ficou no ar desde 28/11 nunca exportou os próprios logs; só o `serviço encerrando` chegou. Causa não identificada. Em processos novos, a checagem da E6 (abaixo) fechou: 65 de 65 tarefas com 1 log no Loki.
- **(b) Busca TraceQL com defasagem.** Na E5, a busca do controle voltou vazia cerca de uma hora depois de criada, e depois funcionou com a mesma janela. Causa não identificada. Na E6, o GET por `trace_id` foi a via usada para todos os traces.

## E6: linha de base (29/11/2026)

### Ponto de partida congelado

- SHA: **`62d2496`** (`chore(e6): conjunto de carga fixo e driver de concorrência`). A partir daqui, nenhum código do agente, da busca, de configuração ou do dataset foi alterado. O commit só adiciona `carga/`.
- Imagem `case-atlas:local` reconstruída a partir desse SHA; agente e busca recriados como processos novos.
- Scripts de análise (`carga/etapas.py`, `tabela.py`, `promql.py`, `arvore.py`) foram escritos depois do SHA, para processar os dados. Não tocam no código medido.

### Carga (definida antes de rodar)

- `carga/conjuntos.json`: 25 tarefas da linha de base, 5 do piloto, 10 da checagem de logs. Perguntas fixas, em português, sintéticas.
- Mistura da linha de base: 6 estreitas, 7 amplas, 5 sem resultado, 7 com várias páginas. É a intenção; o tipo medido está nas tabelas (candidatos e páginas por tarefa).
- Usuários: 5 equipes e 10 posições, pelo índice da tarefa. O mesmo mapeamento nos dois níveis.
- Driver `carga/carga.py`: biblioteca padrão, concorrência configurável. Grava só métricas: tempos, status, `trace_id`, contagens e uso informado. Não grava pergunta nem resposta.

### Checagem de logs (antes de medir)

- Referência no início: coletor aceitou 118 registros; Loki recebeu 118.
- Checagem de completude (10 tarefas, concorrência 5, processos novos): 10 de 10 traces com 1 log no Loki e trace no Tempo. Contadores andaram 10 (128 − 118).
- **Desvio declarado:** essa checagem rodou no agente real (OpenRouter), não no falso, porque o agente de produção não aceita endpoint de modelo falso sem alterar código. Custo: US$ 0,01315 para 10 tarefas.
- Fim da E6: coletor aceitou 183, enviou 183, falhas de exportação 0, Loki recebeu 183. Diferença de 65 = 65 tarefas da E6. **65 de 65 traces com exatamente 1 log no Loki.**
- "Emitidos" é o esperado por construção (1 log terminal por tarefa), não um contador independente dentro do processo. Essa limitação fica registrada.

### Piloto (fora da estatística)

- 5 tarefas, concorrência 1, todas `ok`, sem 429 nem erro do provedor. Custo US$ 0,00288687.
- Projeção com esse custo: linha de base ~US$ 0,04, abaixo do teto de US$ 0,15. Prosseguiu.

### Resultados da linha de base (todos `ok`, n = 25 por nível, sem retentativa)

Data e hora (UTC): completude 14:39:17 a 14:39:34; piloto 14:40:17 a 14:40:34; concorrência 1 de 14:40:41 a 14:42:16; concorrência 5 de 14:42:17 a 14:42:39. Problemas do provedor durante a rodada: nenhum observado (zero 429, zero erro HTTP).

Tabela por etapa (dados brutos; p95 indicativo com n=25). Fração = soma da etapa / soma do total:

Concorrência 1:

| Etapa | p50 (ms) | p95 (ms) | máx (ms) | fração |
|---|---|---|---|---|
| llm (llm.call) | 3420,5 | 7430,1 | 7931,1 | 93,0% |
| busca (tool.search_records) | 112,8 | 1253,4 | 2479,5 | 7,0% |
| autorização (authorization.phase) | 107,1 | 1224,9 | 2379,8 | 6,6% |
| openfga.check | 105,6 | 1207,2 | 2345,9 | 6,5% |
| banco (db.*) | 4,2 | 25,6 | 93,1 | 0,3% |
| retry.wait | 0 | 0 | 0 | 0% |
| resto da tarefa | 0,5 | 1,7 | 2,0 | 0,0% |
| total (agent.task) | 3582,2 | 8486,8 | 9166,6 | 100% |

Concorrência 5:

| Etapa | p50 (ms) | p95 (ms) | máx (ms) | fração |
|---|---|---|---|---|
| llm (llm.call) | 3422,7 | 7316,6 | 8238,7 | 93,9% |
| busca (tool.search_records) | 122,9 | 589,9 | 2309,9 | 6,1% |
| autorização (authorization.phase) | 118,5 | 573,8 | 2210,4 | 5,7% |
| openfga.check | 116,8 | 566,2 | 2178,8 | 5,6% |
| banco (db.*) | 4,0 | 20,9 | 91,8 | 0,3% |
| retry.wait | 0 | 0 | 0 | 0% |
| resto da tarefa | 0,4 | 1,4 | 2,0 | 0,0% |
| total (agent.task) | 3580,3 | 8090,5 | 8830,0 | 100% |

Duração do cliente (s), p50 / p95 / máx: concorrência 1 = 3,59 / 8,49 / 9,17; concorrência 5 = 3,58 / 8,09 / 8,83. Candidatos examinados por tarefa, p50 / máx: 65 / 1404 (nos dois níveis). Páginas de busca, p50 / máx: 1 / 4. Chamadas ao modelo: 2 por tarefa comum, 5 e 6 nas com várias páginas.

Dois traces representativos por nível (árvores completas em `evidence/e6/<rodada>/arvore-*.txt`):
- Concorrência 1, típico: `abff23cb23687781001fcfd0b49ae5bc` (estreita, 3582 ms, 74 candidatos, 1 página).
- Concorrência 1, mais lento: `290ab4d2f99ed9b328c0c3dbd1db0220` (várias páginas, 9167 ms, 1404 candidatos, 4 páginas).
- Concorrência 5, típico: `01052a844c09c94bfce62581b9db7d05` (várias páginas, 3580 ms, 61 candidatos, 1 página).
- Concorrência 5, mais lento: `74ce543fa08330c3fdb396ca1cf5fdd9` (várias páginas, 8830 ms, 311 candidatos, 4 páginas).

Conferência PromQL (bloco da linha de base, por diferença de contadores cumulativos): 54 tarefas `ok`, latência média de tarefa 3,73 s, de llm 1,45 s, de busca vista pelo cliente 0,17 s, de autorização 0,0017 s, de banco 0,0010 s; custo informado US$ 0,039342. Limitação: o exportador envia a cada 60 s e as duas rodadas estão próximas, então o bloco não fecha exatamente com as 50 tarefas da linha de base (54 = 50 + 4 do piloto exportadas depois do início, provável, não verificado). A tabela por etapa usa os traces.

Observações brutas (sem interpretação, para a E7): candidatos examinados por tarefa chegam a 1404, acima do orçamento de 500 por busca; por isso parece ser o total das várias chamadas de busca na mesma tarefa. Não medido separadamente: buscas interrompidas e retentativas (zero nos dois níveis).

### Custo e conferência do /key

- Custo informado, tarefas da E6: piloto 0,00288687; completude 0,01315341; linha de base concorrência 1 0,02644005; concorrência 5 0,01034313. **Total E6: US$ 0,05282346** (65 tarefas). Teto de US$ 0,15: dentro.
- Conferência: último `/key` conhecido 0,00197904 (lido após a primeira tarefa real da E5). Desde então, as duas tarefas reais da E5 (0,00065532) e as 65 da E6. Esperado: 0,00197904 + 0,00065532 + 0,05282346 = **0,05545782**. `/key` lido agora: **0,05545782**. Diferença: 0. A conta assume que não houve outra chamada real entre essas leituras, o que os registros confirmam.
- Limite da chave: US$ 3.

### Limitações da E6

- Só 25 tarefas por nível: p95 indicativo, como pedido.
- Checagem de completude com o modelo real, não o falso (desvio declarado acima).
- Emitidos por processo não foi contado de forma independente (ver acima).
- PromQL não isola as rodadas próximas (exportador de 60 s).
- Mistura: o tipo é a intenção; o tipo medido está nos candidatos e nas páginas.
- Sem medição de CPU, memória, bytes; sem exemplars.
- Logs de processo antigo (pendência a) não resolvidos.
- Busca TraceQL: consultas usadas por ID; a pendência (b) não foi reproduzida nesta rodada.

### Arquivos de evidência (`evidence/e6/`)

- `<rodada>/tarefas.jsonl`, `resumo.json`: resultado por tarefa, sem pergunta nem resposta.
- `<rodada>/etapas.jsonl`, `tabela.md`, `traces/*.json`, `arvore-*.txt`: linha de base.
- `promql-bloco.json`: conferência PromQL.
- `trace_ids.tsv`: 65 trace_ids (piloto, completude, linha de base).
- Varredura: nenhuma pergunta, nenhum e-mail de usuário sintético. Os UUIDs que aparecem são `task.id`, um identificador novo por tarefa.

### Pendências com Renan (E6)

- Aceite da linha de base.
- Decidir se o desvio (checagem de completude com o modelo real) é aceito, ou se a checagem deve ser refeita com um endpoint falso, o que exige mudança de código.
- Decidir a investigação da pendência (a) antes da E7.

## E7: análise e escolha da melhoria (29/11/2026)

Escopo: análise de dados existentes, carga direta sem modelo e escolha de uma candidata. Nenhuma implementação (isso é a E8). Código medido (SHA `62d2496`) sem alteração; só scripts de análise e carga novos. Resultados completos em `evidence/e7/tabelas.md`.

### Gasto da E7

- Modelo: **zero chamadas**. Custo de modelo da E7: US$ 0.
- Consultas à API de geração do OpenRouter (28 + 22 respostas finais, para `finish_reason`): sem custo de modelo. A chave foi lida do `.env` e não foi impressa.
- `/key` lido ao fim da E7: uso **0,05545782**, igual ao fechamento da E6. Confirma que a E7 não gerou gasto de modelo. Limite da chave: US$ 3.

### Verificação do código medido

- Imagens `case-atlas:local` construídas a partir da árvore atual. Diferença de código em relação a `62d2496` nos crates de runtime (`search-api`, `common`, `telemetry`, `seed`, `Cargo.toml`, `Cargo.lock`, `Dockerfile`, `compose.yaml`, `infra`): **vazia**.
- Única mudança de código: módulo `#[cfg(test)]` novo no agente (`crates/agent/src/carga_busca.rs`, registrado em `main.rs`). Não entra no binário de produção. O ID da imagem mudou com o rebuild, mas o código da busca é o mesmo.

### Correção ao parcial e à E6

- A comparação "1404 x 311" estava errada. O máximo de 1404 candidatos (tarefa de várias páginas) é a **ordem 21, nos dois níveis**. O 311 é só a contagem da tarefa mais lenta de c=5 (ordem 20, que tem 311 nos dois níveis). A única tarefa que muda de c=1 para c=5 é a **ordem 23**: 745 candidatos (c=1) x 177 (c=5), porque o modelo escolheu `limite` 100 em c=1 e 20 em c=5.
- O valor 1404 é a soma dos candidatos de todas as buscas da mesma tarefa (4 buscas, nenhuma atingiu o orçamento de 500).

### Linha de base (E6): vazão, concorrência, tokens e custo

- Vazão: 15,79 tarefas/min em c=1 (95 s); 68,18 em c=5 (22 s).
- Concorrência máxima, com margem de 5 ms para o arredondamento do horário: c=1 → 1; c=5 → 5. (A conta sem margem dava 6 em c=5, por arredondamento de milissegundos.)
- Custo: US$ 0,026440 (c=1) e US$ 0,010343 (c=5). Preços derivados dos próprios custos registrados, por ajuste exato: US$ 0,15/M não cacheado, US$ 0,015/M cacheado, US$ 0,60/M saída.
- **Cache (medido):** cache de 51% da entrada em c=1 e 96% em c=5 (era 34% e 49%: a conta antiga usava outro denominador). Na primeira chamada da tarefa o cache é o mesmo prefixo fixo nas duas rodadas (49 de 50 tarefas com o mesmo valor, 368 ou 384 tokens). A hipótese "c=5 reaproveitou o prompt inteiro porque repetiu as perguntas" **não se confirma**. A diferença está nas chamadas seguintes da mesma tarefa (49% x 96%). O mecanismo não está identificado.
- **Diferença de custo entre c=1 e c=5 (US$ 0,016097):** 84% vem do cache (24 tarefas com argumentos idênticos, mesmas 59 chamadas pareadas) e 16% do `limite` 100 x 20 na ordem 23.

### Tempo de modelo: o que o modelo escreve

- Regressão `llm.call` (n = 122): **4,20 ms por token de saída** (R² 0,872) e intercepto de 795 ms por chamada. Entrada, sozinha, explica pouco (R² 0,013). Com as duas variáveis: 4,19 ms por token de saída e 0,0104 ms por token de entrada.
- Chamadas que viram tool_call (n = 72): 6,38 ms por token de saída (R² 0,547). Respostas finais (n = 50): 4,16 ms por token (R² 0,891).
- Divisão do tempo de modelo (175,9 s somados): saída ~45%, custo fixo por chamada ~52%, entrada ~3%. A parte fixa por chamada é a maior, e não depende de quanto o modelo escreve.
- Custo: 31% vem da saída (somando as duas rodadas); 21% em c=1 e 54% em c=5.

### Respostas cortadas (achado)

- **14 de 25 tarefas em cada nível (56%) terminaram com resposta final cortada em 512 tokens**, e o agente as marcou como `ok`. A API de geração confirmou `finish_reason = length` nas 28 chamadas cortadas. As 22 respostas finais não cortadas terminaram com `stop`. Taxa de `stop` nas respostas finais: 44%.
- Lacuna: `finish_reason` **não é gravado** no span `llm.call`. Os IDs de geração existem (122 de 122), por isso a verificação foi possível pela API. Proposta: gravar `llm.finish_reason` no span, com o valor do provedor e sem conteúdo. Isso muda o código medido, então só entra com decisão de Renan (E8).

### Carga direta na busca (sem modelo)

- SHA confirmado (ver acima). 200 requisições por nível, 50 usuários (5 equipes), 8 perfis de filtro fixos, `limite` 20 ou 100. Cada requisição envia seu próprio `traceparent`; as etapas vêm dos traces no Tempo.
- **Resultados (todos 200/200 OK, sem erro e sem busca interrompida pelo orçamento):**

| Nível | Vazão (req/s) | Pedido no servidor p50 / p95 (ms) | Check médio / p95 (ms) | OpenFGA CPU máx |
|---|---|---|---|---|
| 1 | 0,83 | 169 / 968 | 2,30 / 3,59 | 148% |
| 5 | 1,77 | 245 / 1260 | 3,12 / 4,88 | 436% |
| 10 | 1,82 | 384 / 2048 | 5,06 / 9,02 | 494% |
| 25 | 1,88 | 945 / 4788 | 11,80 / 21,74 | 496% |
| 50 | 1,88 | 1761 / 9358 | 21,64 / 43,16 | 488% |

- **Autorização é 97–99% do tempo do pedido no servidor** (em todos os níveis). Cada busca faz 160 checks (determinístico: mesmos pedidos, mesmo resultado), e 72% são negados.
- A vazão satura em ~1,9 req/s a partir de c=5. O gargalo está no OpenFGA (CPU), não na aplicação da busca (CPU 16% a 74%). O Postgres sobe de 49% para 179% de CPU.
- Consultas do banco são pequenas, mas crescem: `candidatos` 3,7 ms (c=1) → 9,8 ms (c=50); `acquire` 0,2 → 3,4 ms.
- Interpretação: a latência da busca em concorrência alta é dominada pelo custo de cada check no OpenFGA. A busca responde por 6–7% do tempo da tarefa com modelo (E6), mas isso muda em carga alta.

### Candidatas (hipóteses escritas antes de qualquer implementação)

| # | Candidata | Evidência | Efeito esperado (hipótese) | Risco | Esforço | Como medir antes/depois |
|---|---|---|---|---|---|---|
| **A2** | Instrução de resposta curta (resumo, contagem, próximo passo) mantendo `AGENT_MAX_TOKENS` 512 | 56% das finais cortadas; saída pesa 45% do tempo de modelo; 4,19 ms por token | Saída das finais: −65% (estimativa: 349 tokens × 28 cortadas, sobre 14.945 tokens de saída das finais). Tempo: ~0,8 s por tarefa em média, p95 mais de ~1 s (estimativa). Custo: −16% (estimativa) | Resposta mais curta pode deixar de cobrir o pedido. Precisa de critério de qualidade (abaixo) | ~0,5 dia (prompt, testes) | E8 com modelo real, mesma janela, pareado; taxa de `stop`, tokens, tempo, custo |
| B | Máximo de `limite` em 20 no schema da ferramenta (hoje 100) | `limite` 100 em 10 de 70 buscas; ordem 23 com 745 candidatos e 17 mil tokens não cacheados extras (US$ 0,0026) | Candidatos e tokens de entrada nas buscas largas, menos ~75% na ordem 23 (estimativa) | Listagens completas podem exigir mais páginas e mais chamadas ao modelo, cada uma com ~0,8 s fixos | ~1 hora + testes | candidatos por tarefa, chamadas por tarefa, completude (mesmo critério de A2) |
| A | Subir `AGENT_MAX_TOKENS` para 1024 | 56% das finais cortadas | Mais respostas completas, mas +2,1 s e +US$ 0,0003 por chamada que chegar ao novo teto (medido na regressão) | Piora latência e custo; pode não resolver se a resposta for longa | 1 hora | taxa de `length`, tempo, custo |
| K | Checagem em lote no OpenFGA (`BatchCheck`), mantendo a decisão no OpenFGA | Autorização = 97–99% do pedido; 160 checks por pedido; CPU do OpenFGA satura em c ≥ 5 | Menos viagens por busca. Se o custo for na resolução do próprio OpenFGA, o ganho em carga alta é pequeno (incerto) | Decisões precisam ser idênticas (teste de equivalência); disponibilidade do `BatchCheck` na v1.23 **não verificada** | ~1 dia | carga direta gratuita, mesmos níveis e perfis; equivalência por usuário e filtro |

Descartadas (não entram como candidatas): **cache de decisões de autorização na busca**, porque autorização precisa ser viva (permissão pode mudar); **pré-filtro por equipe em SQL**, porque viola a regra de decisão só no OpenFGA; **C (prefixo estável para cache)**, que vira regra do protocolo E8, não melhoria (ver abaixo).

### Recomendação

**A2.** Três motivos com dados medidos: (1) a saída é a maior parte do tempo de modelo (45%) e 56% das respostas finais estão sendo cortadas, então é também um problema de qualidade; (2) a mudança não toca a autorização; (3) o custo de implementar é baixo e a medição é direta. Para a busca, **K** é o candidato mais forte, mas o efeito de ponta a ponta é menor: a busca responde por ~6–7% do tempo da tarefa com modelo. K pode ser medido de graça na carga direta, então é um bom candidato para a próxima fase, se você quiser. **Quem decide é Renan.**

### Critério de qualidade para A2 (definido antes de implementar)

- `finish_reason = stop` em **≥ 95%** das respostas finais (linha de base: 44%).
- Cobertura: Renan revisa, localmente e sem gravar o texto, uma amostra das respostas e marca "cobre", "parcial" ou "não cobre" o pedido. Meta: ≥ 90% "cobre" e nenhum "não cobre" nas tarefas de listagem.
- Sem aumento de falhas nas chamadas de ferramenta (validação de argumentos).
- Telemetria: só contagens e booleanos; nada de texto da resposta.

### Protocolo da E8 (controle contra o cache e a ordem)

1. **Pareamento por argumentos:** comparar "antes" e "depois" nas tarefas que usaram os mesmos argumentos de ferramenta (24 de 25 na linha de base; a ordem 23 é a exceção). Mostrar também o conjunto completo.
2. **Controle re-executado na mesma janela:** blocos alternados A0 (antes), A1 (depois), A0, A1, com o mesmo conjunto de perguntas. Isso separa o efeito da candidata da variação do provedor.
3. **Cache:** usar conjuntos de perguntas **equivalentes** (mesmos tipos, texto diferente) em cada bloco, para que repetições dentro do bloco não favoreçam um dos lados. Ordem alternada dentro de cada bloco. Comparar sempre em **tokens não cacheados** além de dólares, e reportar o cache separado por posição (primeira chamada x demais).
4. **Métricas por candidato e por token:** tokens de saída por chamada, `finish_reason`, ms por chamada (regressão), ms por check, checks por tarefa, tempo do pedido no servidor, custo.
5. **Carga direta (gratuita):** repetir os níveis 1, 5, 10, 25 e 50 com o mesmo perfil, para K e para A2 se houver mudança de código do agente. Teste de equivalência: mesmo usuário e filtros devem dar o mesmo resultado antes e depois.
6. **Orçamento:** E8 com modelo real depende de autorização explícita. Estimativa com os custos da E6: ~US$ 0,018 por 25 tarefas (média de c=1 e c=5). Com 2 braços × 2 blocos × 25 tarefas, ~US$ 0,07, sujeito a variação do cache.

### Limitações da E7

- **n = 25 por nível** na linha de base; p95 indicativo.
- **Mecanismo do cache não identificado.** O que foi medido é a diferença de cache entre as rodadas, não a causa.
- **`finish_reason` não gravado** no span: a verificação foi feita pela API de geração, não pelo trace.
- **Prometheus por nível não serve** nesta carga: exportador de 60 s contra janelas de ~2 min. A primeira série da carga direta teve o c=1 zerado por isso. A conferência usa o total acumulado: 6 × 31 965 checks, bate com os níveis rodados.
- **Primeira série da carga direta invalidada para Prometheus** por um rebuild que recriou o contêiner da busca no meio da sequência (corrigido com guarda por nível). Os dados do cliente da primeira série são válidos, mas a série final é a segunda.
- **Uma rodada por nível**, sem repetição em dias diferentes: a variação do provedor entre horários não foi medida.
- **Preços derivados** dos próprios custos registrados (ajuste em 122 chamadas). São exatos para esse conjunto, mas não são a tabela pública do provedor.
- **Os traces de busca da carga direta** dependem do Tempo; foram lidos com retentativa e sem nenhum trace ausente.

### Incidentes e decisões operacionais da E7

- **Rebuild com `--build` por nível** recriou o contêiner da busca no meio da primeira série. Corrigido: imagem construída uma vez, sem rebuild entre níveis, com guarda que invalida o Prometheus de um nível se o contêiner mudar.
- **Disco**: 89% em todo o período (limite de 91% não foi atingido).
- **Memória**: a extração de traces foi encerrada pelo sistema com memória crítica (940 MB livres). Retomada com aval de Renan: serviços do projeto parados com `stop` (busca, agente, OpenFGA, Postgres), `lgtm` intocado, leitura de traces um por vez com piso de 1,2 GB. Os níveis 25 e 50 foram lidos com sucesso (200 de 200 traces cada).
- Nenhum contêiner de outro projeto foi tocado.

### Arquivos (`evidence/e7/`)

- `tabelas.md`: todas as tabelas acima, com a origem de cada uma.
- `analise.json` (vazão, concorrência, custo, relações, por tipo), `analise_b.json` (decomposição de tokens e custo, pareamento), `analise_c.json` (regressão, cache por posição, finish_reason, cenário A2).
- `carga_busca_resumo.json` (cliente e `docker stats`), `carga-busca/c*/requisicoes.jsonl`, `carga-busca/c*/etapas.jsonl`, `carga-busca/resumo_etapas.json` (sem texto de pergunta nem de resposta; IDs de trace são aleatórios por requisição).
- Varredura: sem pergunta, sem resposta, sem chave, sem e-mail de usuário.

### Pendências com Renan (E7)

1. Escolher a candidata (recomendo **A2**) e autorizar a E8.
2. Aprovar o critério de qualidade de A2 e definir quem faz a revisão de cobertura (Renan).
3. Decidir se `finish_reason` entra como atributo do span `llm.call` (muda o código medido; vira nova versão na E8).
4. Autorizar o orçamento da E8 com modelo real (endpoint, orçamento e limite, no formato do WORKLOG).
5. Decidir se K (`BatchCheck`) é investigado depois, de graça, na carga direta.
