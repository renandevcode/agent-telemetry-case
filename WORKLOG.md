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
- [ ] E2 a E10: não iniciadas (E2 começa agora, sob pedido de Renan)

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

## Pendências e dependências de Renan

- Criar a chave no OpenRouter, com limite de crédito próprio, e exportar `OPENROUTER_API_KEY`. Não colar a chave na conversa.
- Autorizar orçamento e piloto. Teto de reembolso do enunciado: R$ 70.
- O piloto usa os critérios de aceite do plano, seção 2.
- Relatar a Renan qualquer impedimento real do endpoint antes de propor troca de modelo.
- Autorizar a limpeza do cache de build do Docker: `docker builder prune --filter until=168h`. Remove só cache sem uso há mais de 7 dias, até 16,6 GB. Não remove imagens, containers nem volumes. Sem essa limpeza, o build da imagem e os logs no LGTM ficam bloqueados.
- Subir o limite da chave do OpenRouter antes da linha de base, com base na estimativa pós-piloto.
- Autorizar piloto e orçamento. Não autorizado nesta etapa; a E1 não faz chamadas pagas.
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
