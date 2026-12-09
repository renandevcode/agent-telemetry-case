# Case Dados & IA Atlas: telemetria de um agente de CRM

Um agente responde perguntas sobre um CRM **sintético**, com busca autorizada por permissão, e registra
traces, métricas e logs no Grafana. O repositório é privado. Os dados são fictícios.

## Arquitetura

```mermaid
flowchart LR
  C[Carga / demo] -->|POST /tasks| A[agent]
  A -->|OpenRouter, provedor fixado| M[(modelo)]
  A -->|busca| S[search-api]
  S --> P[(PostgreSQL: CRM)]
  S --> F[OpenFGA: permissões]
  A -. OTLP/HTTP .-> L[LGTM: Tempo, Prometheus, Loki, Grafana]
  S -. OTLP/HTTP .-> L
```

## Pré-requisitos

- Docker com Compose v2.
- Rust 1.100.0 e Cargo, para os testes no host (`rustup toolchain install 1.100.0`).
- OpenSSL, para gerar segredos.
- Uma chave do OpenRouter, com limite de crédito configurado na própria chave.
- Disco: a instalação limpa foi feita com 20 GB livres.

## Instalação

Tempos medidos na instalação limpa de 02/12/2026 (máquina com 8 CPUs, disco de 234 GB). Log bruto em
`evidence/e10/instalacao/tempos.log`.

1. **Clonar** (1 s): `git clone --branch <branch> <url-do-repositório> atlas && cd atlas`
2. **Configurar** (manual): `cp .env.example .env` e preencher:
   - `OPENROUTER_API_KEY`: a sua chave. Não vai para o repositório nem para logs.
   - `POSTGRES_PASSWORD` e `OPENFGA_DB_PASSWORD`: `openssl rand -hex 16`.
   - `CURSOR_HMAC_KEY`: `openssl rand -hex 32`.
   - `AGENT_PORT`: use `18080` se a `8080` estiver ocupada (nesta máquina estava, com outro projeto).
   - `GRAFANA_PORT`: opcional, padrão `3000`, publicada só em `127.0.0.1`.
3. **Subir tudo, em um comando**: `scripts/subir.sh`. Ele baixa as imagens, constrói a aplicação, sobe banco,
   OpenFGA e observabilidade, carrega o CRM e as permissões, grava os IDs do OpenFGA no `.env` e espera o agente
   responder em `/ready`. Pode ser rodado de novo sem perder dados. Ao final imprime as URLs do agente e do Grafana.
   Não apaga volumes. Código de saída 0 quer dizer que o ambiente está no ar.
4. **Conferir**: `curl -s http://127.0.0.1:${AGENT_PORT:-8080}/ready` deve responder `{"status":"ok"}`. A busca fica só
   na rede interna: `docker run --rm --network case-atlas_internal busybox:1.37 wget -qO- http://case-atlas-search-api-1:8081/ready`
   deve responder `{"status":"ok"}`.

Os passos que o script executa, para quem quiser rodar à mão: `docker compose pull --ignore-buildable`;
`docker compose build`; `docker compose up -d postgres openfga lgtm`; `docker compose --profile seed run --rm seed load`
(copiar as linhas `OPENFGA_STORE_ID` e `OPENFGA_MODEL_ID` para o `.env`); `docker compose up -d --no-deps search-api agent`.
Para atualizar apenas a aplicação, use `--no-deps`. O LGTM possui volumes; em instalações antigas, execute `scripts/persistir_lgtm.sh` antes de recriá-lo para preservar também `/var/tempo`.
Os tempos abaixo são da instalação limpa com `build --no-cache`, que o script não usa.

Tempo de instalação: cerca de 13 min medidos com as imagens base já baixadas, mais o tempo de rede dos pulls; a primeira tentativa levou 26 min com falha de rede. Log bruto em `evidence/e10/instalacao/tempos.log`.

Se o volume do Postgres já existir com outra senha, recupere a configuração correspondente ao volume ou ajuste a credencial no banco preservando seus dados.

## Testes

```sh
cargo test --workspace                                           # host; 111 s com compilação
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
docker compose --profile test run --rm tests                    # integração: OpenFGA e PostgreSQL reais
cargo clean                                                      # libera o disco depois dos testes
```

Validação integrada em 08/12/2026:

- `cargo test --locked --offline --workspace`: 103 aprovados e 25 ignorados.
- Integração Docker: 23 aprovados, com PostgreSQL, OpenFGA, busca e LGTM reais e modelo simulado.
- Teste OTLP repetido após corrigir a persistência do Tempo; trace, métrica e logs preservados após recriação controlada do LGTM.
- `fmt`, `clippy -D warnings`, ShellCheck e configuração do Compose passaram. Detalhes no WORKLOG.

O teste de isolamento com o modelo real (`tests-real`) gasta crédito e não está nesta lista.

## Ferramentas em Rust e análises em Python

O driver de carga (`carga`) e a ferramenta de alertas (`alertas`) são Rust, no crate `crates/carga`, como pede o
plano. Os scripts de análise em `carga/*.py` continuam em Python, com biblioteca padrão. O plano exige justificar
outra linguagem. O motivo registrado: as análises foram escritas depois da versão medida, para ler as evidências
sem tocar no código do agente, e Python era o mais direto para isso. Não está registrado por que Python e não Rust
para as análises; essa escolha ainda precisa ser confirmada.

## Carga em dois níveis (smoke)

Use o conjunto `piloto` (5 tarefas) com concorrência 1 e 5. Para a medição completa, use `base` (25 tarefas).

```sh
cargo build -q --release -p carga   # uma vez, antes da medição
target/release/carga --conjunto piloto --concorrencia 1 --saida evidence/e10/smoke-c1 --agente http://127.0.0.1:18080
target/release/carga --conjunto piloto --concorrencia 5 --saida evidence/e10/smoke-c5 --agente http://127.0.0.1:18080
```

Resultado medido: 5 de 5 tarefas `ok` em cada nível. Duração do conjunto: 14 s (c=1) e 4 s (c=5). Custo: cerca de US$ 0,0001,
pela leitura da chave, que tem atraso.

Demo (3 tarefas sintéticas, imprime o `trace_id` de cada uma):

```sh
AGENT_PORT=18080 carga/demo.sh
```

## Onde ver traces, métricas e logs

Os comandos para explorar a pilha, com saída esperada e custo, estão em `docs/explorar.md`.

Grafana em `http://127.0.0.1:${GRAFANA_PORT:-3000}`, em **Explore**: fontes `tempo`, `prometheus` e `loki`.
As consultas prontas estão em `docs/consultas_demo.md`. Os alertas ficam em **Alerting → Alert rules → pasta Atlas**.

## Avisos no Slack

1. Crie um webhook de entrada no Slack (app com *Incoming Webhooks* ativo, canal escolhido) e copie a URL.
2. Coloque a URL no `.env`, na linha `SLACK_WEBHOOK_URL=`. Ela é um segredo: não a cole em chats nem em arquivos versionados.
3. Com o `lgtm` no ar, rode `scripts/configura_slack.sh`. Ele grava o contato `atlas-slack` e aponta a rota padrão do Grafana para ele.

Limitação medida: o Grafana só aceita o webhook em `settings.endpointUrl`. Por isso a URL fica guardada no banco do Grafana, em texto, e aparece para quem abrir o contato na interface. Esse banco fica dentro do contêiner, em um Grafana local, mas a URL ainda deve ser tratada como segredo. Se a URL vazar, remova o webhook no Slack e gere outro.

## SLOs e alertas

`docs/slo.md`: quatro SLIs com alvos e a conta de cada um, três alertas com o limiar e o runbook, e a validação
sobre o histórico.

O agente exige a migração `0002_agent_task_runs.sql`, aplicada pelo `seed` na subida.
Ele confirma a aceitação no PostgreSQL antes de chamar o modelo. Sem registro disponível,
`/ready` e novas tarefas retornam 503. O registro guarda somente metadados técnicos e consumo.

```bash
docker compose exec agent agent --resumo-tarefas
docker compose exec agent agent --consultar-tarefa UUID_DO_X_REQUEST_ID
```

O resumo consolida aceitações dos últimos 28 dias cujo prazo já venceu, inclusive falhas e
resultados desconhecidos após interrupção. Exclui usuários rejeitados e distingue sucesso de
sucesso em até 6 s, medidos da aceitação à conclusão persistida. Sem denominador, as frações
são `null`. Não comprova correção da resposta nem recebimento pelo cliente. O `request_id`
correlaciona execuções; repetir a requisição não deduplica nem impede nova cobrança.

As métricas `atlas.tarefa.aceitas`, `atlas.tarefa.finalizadas`, `atlas.tarefa.em_andamento`
e `atlas.tarefa.resultados_desconhecidos` ajudam no diagnóstico, mas podem perder incrementos
numa queda antes da exportação. A coorte persistida é a referência para auditoria. O A1 usa
términos confirmados e desconhecidos reconciliados na janela; A2 continua sendo p95 do executor
entre sucessos. `atlas.llm.uso_cobertura` informa, por campo e resultado da tentativa, se o
provedor informou consumo: zero informado e valor ausente são distintos. Registros operacionais
finalizados são removidos após 35 dias; métricas têm retenção de 30 dias e traces e logs de 14 dias.

## Evidência

- `evidence/e6`: linha de base (conjuntos `base`, `completude` e `piloto`).
- `evidence/e7`: análise de dados e escolha da melhoria (carga direta na busca, sem modelo).
- `evidence/e8`: medição da melhoria (A2) contra a linha de base (B1), e a variante A3.
- `evidence/e9`: alertas: validação sobre o histórico, disparos ao vivo e estados.
- `evidence/e10`: instalação limpa (tempos), smoke test, demo e exportações do Prometheus e do Tempo.
- `docs/tabela_etapas.md`: tempo por etapa na linha de base. `docs/antes_depois.md`: intervalos de confiança.

## Decisões de projeto

- **Fail-closed.** A busca só devolve registros que o OpenFGA autoriza. Se o OpenFGA falhar, a busca aborta
  e não libera nenhum registro.
- **Cursor assinado.** O cursor de paginação é assinado com `CURSOR_HMAC_KEY`. Cursor de outros filtros ou de outro
  usuário é rejeitado.
- **Identidade vinda da tarefa.** O usuário vem da tarefa, e não do texto da pergunta.
- **Telemetria sem conteúdo.** Não sai pergunta, resposta, conteúdo do CRM, ID de registro nem e-mail. A telemetria do agente e da
  busca não tem atributo de usuário. Exceções fora da tarefa: o log de divergência do `seed` grava o UUID de um
  usuário sintético, e a carga grava em `evidence/` um hash truncado do e-mail sintético.
- **Modelo e provedor fixados.** Provedor `mistral/zdr`, sem fallback: se ele não atender, a chamada falha.

## Limitações conhecidas

- O ambiente validado possui contato Slack. As verificações locais usam silêncio temporário; configurar um contato não comprova entrega de notificação.
- A busca não ordena por valor.
- O agente não pagina sozinho: a próxima página depende de a pessoa pedi-la.
- A completude técnica usa respostas finais; não mede correção semântica nem qualidade no domínio.
- As métricas são exportadas a cada 10 s; histogramas incluem 6 s, mas o p95 ainda é interpolado.
- Não há rótulo de concorrência nas métricas: c=1 e c=5 se separam pelas janelas de cada rodada.
- Os contadores incluem tráfego de teste.
- O LGTM usa volumes persistentes em `/data` e `/var/tempo` (live-store/WAL do Tempo 3). Persistência não substitui backup; a migração de uma instalação antiga é tratada por `scripts/persistir_lgtm.sh`.

## Chave do OpenRouter

Obtenha a chave no OpenRouter e configure um limite de crédito. Ela vai só no `.env`, que está no `.gitignore`.
O `.env.example` contém apenas os nomes das variáveis, sem valores.
