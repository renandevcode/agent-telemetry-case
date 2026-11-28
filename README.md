# Case Dados & IA Atlas: telemetria de um agente de CRM

Sistema pequeno em Rust com três componentes reais: um agente que usa tool calling com um modelo de IA, uma API de busca com PostgreSQL e autorização por OpenFGA, e a telemetria (traces, métricas e logs) dessas operações.

**Estado atual: E1 e E2 aceitas; E3 implementada, aguardando aceite.** Existem os dois serviços com saúde e prontidão, o Compose com PostgreSQL, OpenFGA (no PostgreSQL, em banco separado) e LGTM, a exportação dos três sinais verificada no backend, e a carga determinística do CRM e das relações de autorização, com verificação de consistência. Ainda não há busca, agente com tool calling nem experimentos. Plano completo em `Plano_Desenvolvimento_Case_Atlas.md`; decisões, pendências, provas e registro de tempo e uso de IA em `WORKLOG.md`.

**Uso de IA:** o código, os testes e os documentos foram produzidos com Claude Code, com revisão e decisões do autor. Os commits não trazem atribuição de IA, por política do projeto. O detalhamento está em `WORKLOG.md`, seção "Tempo e uso de IA".

## Requisitos

- Rust 1.100.0 e Cargo, para testes locais. Com rustup: `rustup toolchain install 1.100.0`.
- Docker com Compose v2.
- Espaço: as imagens fixadas ocupam cerca de 6 GB (a LGTM sozinha tem 3,8 GB). O build da imagem compartilhada precisa de espaço extra. Medido na E1 e na E2 em uma máquina com 8 CPUs, 7 GB de RAM e disco de 234 GB: o disco ficou em 97–98% de uso. Com essa folga, o LGTM chegou a limitar escritas em uma fase da E1 (ver limitações).

## Configuração

Copie `.env.example` para `.env` e preencha localmente. O `.env` nunca é versionado.

| Variável | Uso |
|---|---|
| `OPENROUTER_API_KEY` | Chave do OpenRouter. Lida do ambiente pela aplicação, sem ser impressa em logs ou erros. Configure um limite de crédito na própria chave. Ainda não é usada pela E1 nem pela E2. |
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

Os testes do crate `seed` cobrem o gerador: contagens do plano, 1.400 registros por usuário, 5.550 tuplas e determinismo. Não dependem de serviços.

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

Dez testes rodam contra o OpenFGA e o PostgreSQL reais, com a carga do seed já feita. Quatro cobrem a autorização (`seed`), seis cobrem a busca (`search-api`):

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
- `egress`: rede com saída, usada pelo agente. Ainda sem uso até a E4, quando o agente chamar o OpenRouter.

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
