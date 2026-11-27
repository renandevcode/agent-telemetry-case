# Case Dados & IA Atlas: telemetria de um agente de CRM

Sistema pequeno em Rust com três componentes reais: um agente que usa tool calling com um modelo de IA, uma API de busca com PostgreSQL e autorização por OpenFGA, e a telemetria (traces, métricas e logs) dessas operações.

**Estado atual: E1 aceita; E2 em andamento.** Hoje existem os dois serviços com saúde e prontidão, o Compose com PostgreSQL, OpenFGA e LGTM, e a exportação dos três sinais verificada no backend (traces no Tempo, métricas no Prometheus, logs com `trace_id` no Loki). Ainda não há busca, autorização, agente com tool calling, dados nem experimentos. Plano completo em `Plano_Desenvolvimento_Case_Atlas.md`; decisões, pendências, provas e registro de tempo e uso de IA em `WORKLOG.md`.

**Uso de IA:** o código, os testes e os documentos foram produzidos com Claude Code, com revisão e decisões do autor. Os commits não trazem atribuição de IA, por política do projeto. O detalhamento está em `WORKLOG.md`, seção "Tempo e uso de IA".

## Requisitos

- Rust 1.100.0 e Cargo, para testes locais. Com rustup: `rustup toolchain install 1.100.0`.
- Docker com Compose v2.
- Espaço: as imagens fixadas ocupam cerca de 6 GB (a LGTM sozinha tem 3,8 GB). O build da imagem compartilhada precisa de espaço extra. Em uma máquina com 8 CPUs, 7 GB de RAM e disco de 234 GB, o disco ficou em 97–99% de uso durante a E1. Com essa folga, o LGTM limitou escritas em uma fase da E1 (ver limitações).

## Configuração

Copie `.env.example` para `.env` e preencha localmente. O `.env` nunca é versionado.

| Variável | Uso |
|---|---|
| `OPENROUTER_API_KEY` | Chave do OpenRouter. Lida do ambiente pela aplicação, sem ser impressa em logs ou erros. Configure um limite de crédito na própria chave. Ainda não é usada pela E1. |
| `POSTGRES_PASSWORD` | Senha local do PostgreSQL. Sem ela, o Compose recusa a subida. |

Variáveis opcionais dos serviços, com padrão já definido no Compose:

| Variável | Padrão no Compose | Uso |
|---|---|---|
| `BIND_ADDR` | `0.0.0.0:8080` (agente) e `0.0.0.0:8081` (busca) | Endereço de escuta do serviço |
| `AGENT_PORT` | `8080` | Porta do host publicada para o agente, em `127.0.0.1`. Use outra se `8080` estiver ocupada, como nesta máquina (`AGENT_PORT=18080`) |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | `http://lgtm:4318` | Receptor OTLP/HTTP. O exportador acrescenta o caminho de cada sinal |
| `RUST_LOG` | `info` | Filtro dos logs e spans do `tracing` |

## Testes e verificações locais

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

## Subir o ambiente

```sh
docker compose up -d --build
```

Build e subida medidos na E1: build em cerca de 2 min; agente e busca prontos em cerca de 4 s, com a imagem já construída. Não é medição de instalação limpa.

Endpoints publicados somente em `127.0.0.1`:

- Agente: `http://127.0.0.1:${AGENT_PORT:-8080}/health` (liveness) e `/ready` (readiness).
- Grafana: `http://127.0.0.1:3000`.

A API de busca não é publicada no host. Para testar sua prontidão, use um container na rede interna do Compose:

```sh
docker run --rm --network case-atlas_internal busybox:1.37 wget -qO- http://case-atlas-search-api-1:8081/ready
```

Limpeza: `docker compose down` para os containers e preserva o volume do PostgreSQL. `docker compose down -v` apaga o volume e é destrutivo; use somente se quiser recomeçar do zero.

## Rede

- `internal`: rede sem saída para fora do host. Busca, banco, OpenFGA e LGTM ficam aqui.
- `egress`: rede com saída, usada pelo agente. Ainda sem uso até a E4, quando o agente chamar o OpenRouter.

## Modelo e endpoint

- Modelo: Mistral Small 4, `mistralai/mistral-small-2603`, escolhido e aprovado pelo autor. A validação operacional ocorre no piloto.
- Requisições fixam o provedor com `provider.only` = `mistral/zdr`, `allow_fallbacks: false` e `require_parameters: true`.
- Raciocínio desligado com `reasoning.effort: "none"`.

**Limitação de verificação do endpoint:** a fixação é enviada na requisição, mas a resposta da API informa só o provedor (`Mistral`), não a tag do endpoint efetivo. A consulta de geração pelo ID (`GET /api/v1/generation`) também não traz a tag. Portanto, a confirmação do endpoint efetivo não é possível pela resposta. O relatório declara o provedor como verificado e a tag como fixada na requisição, não como comprovada.

## Limitações conhecidas

- **Disco quase cheio:** o host está com 97% de uso (8,2 GB livres). O LGTM chegou a limitar escritas (`throttling writes`) antes da recriação. Esse bloqueio sumiu depois de recriar o LGTM, mas a causa não foi isolada além do aviso de disco. Com mais uso de disco, o risco volta.
- **Tempo de inicialização medido só em ambiente aquecido** (imagem já construída). Não há medição de instalação limpa; não há número para o limite de 15 minutos da entrega.
- **Cursor por posição (E3):** a posição revela, indiretamente, quantos candidatos foram negados. O modelo não deve conseguir decodificá-la nem precisa dela. O cursor é vinculado ao usuário por HMAC e não expira.
- **OpenFGA em memória** na E1. Na E2 passa a usar o PostgreSQL, em banco separado.
- **Prontidão sem dependências:** nesta etapa, `/ready` só confirma que o processo subiu. A checagem de PostgreSQL e OpenFGA entra na E2.
- **Logs fora de span:** os logs da E1 são emitidos dentro de spans (`ops.startup`, `ops.listen`, `ops.probe`), então carregam `trace_id`. Ainda não foi auditado se bibliotecas de terceiros emitem logs fora de span. Enquanto não for auditado, o requisito de `trace_id` em cada linha não está integralmente comprovado.
- **Chave do OpenRouter** verificada em 27/11/2026 é de conta gratuita (`is_free_tier`), com limite de US$ 0,50 configurado na chave.
