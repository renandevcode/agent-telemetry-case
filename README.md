# Case Dados & IA Atlas

Agente em Rust que responde perguntas sobre um CRM sintético usando uma busca autorizada pelo
OpenFGA. Traces, métricas e logs permitem acompanhar a execução no Grafana, sem exportar pergunta,
resposta ou conteúdo do CRM.

## Arquitetura

```mermaid
flowchart LR
  C[Carga / cliente] -->|POST /tasks| A[agent]
  A -->|OpenRouter| M[Modelo: Mistral Small 4]
  A -->|busca autorizada| S[search-api]
  A -->|metadados de execução| P[(PostgreSQL)]
  S -->|CRM sintético| P
  S --> F[OpenFGA]
  A -. OTLP/HTTP .-> L[Grafana / Tempo / Prometheus / Loki]
  S -. OTLP/HTTP .-> L
```

O modelo é `mistralai/mistral-small-2603`, com provedor `mistral/zdr` fixado e sem fallback.
A identidade vem da tarefa, não de argumentos escolhidos pelo modelo. Cada candidato passa pelo
OpenFGA; se a autorização falhar, a busca aborta sem liberar registros. O cursor de paginação é
assinado e vinculado ao usuário e aos filtros.

## Entrega

O [relatório de uma página](REPORT.md) reúne arquitetura, medições reais, melhoria, SLOs e alertas.
O PDF correspondente é enviado como anexo na entrega.

## Instalação

Pré-requisitos no Linux: Git, Bash, curl, OpenSSL, Docker com Compose v2 e uma chave do OpenRouter com limite de crédito.
O usuário precisa conseguir executar `docker compose` no terminal.
Para compilar/testar ou gerar carga no host, use Rust/Cargo 1.100.0 e Python 3; alguns testes do Cargo executam as análises
Python. Reserve espaço para as imagens e compilações: o ensaio anterior começou com cerca de 20 GB livres.

```sh
git clone https://github.com/renandevcode/agent-telemetry-case.git
cd agent-telemetry-case
bash scripts/subir.sh
```

Na primeira execução, cole sua chave do OpenRouter quando solicitado. A entrada fica oculta.
O script cria o `.env` com acesso restrito ao seu usuário e gera automaticamente as senhas dos
bancos e o segredo do cursor. Configurações existentes são preservadas. Não precisa instalar
Rust ou Python para subir a aplicação pelo Docker.

Cada avaliador usa sua própria chave, com saldo e limite de crédito configurados no provedor.
A configuração e a subida não chamam o modelo; enviar uma pergunta pela interface gera cobrança.
O modelo já está fixado em `mistralai/mistral-small-2603`, via OpenRouter, provedor `mistral/zdr`.

Para apenas preparar a configuração, execute `bash scripts/configurar.sh`. Em ambiente sem
terminal interativo, forneça `OPENROUTER_API_KEY` pelo ambiente. Não coloque a chave no comando
salvo no histórico. A entrega não inclui chave de API nem o arquivo `.env`.

Configurações opcionais no `.env`:

| Variável | Configuração |
|---|---|
| `AGENT_PORT` | Padrão `8080`; altere se a porta estiver ocupada |
| `GRAFANA_PORT` | Padrão `3000`; altere se a porta estiver ocupada |
| `SLACK_WEBHOOK_URL` | Opcional; não é necessário para executar ou avaliar |

Os IDs `OPENFGA_STORE_ID` e `OPENFGA_MODEL_ID` são preenchidos pela subida.
Se já existir um volume de banco, mas faltarem suas senhas no `.env`, a configuração interrompe:
recupere as credenciais existentes. O script não apaga volumes nem troca essas senhas.
Configuração manual continua disponível pelo `.env.example`.

Para conferir a execução:

```sh
docker compose ps
docker compose exec -T agent agent --check-ready
docker compose exec -T search-api search-api --check-ready
```

A subida constrói a imagem compartilhada, aplica migrações, carrega os dados e as permissões,
verifica os IDs efetivos e espera busca e agente ficarem prontos. Não chama o modelo.
`/health` indica vida do processo; `/ready` verifica dependências. As portas publicadas usam somente `127.0.0.1`.

Para consultar a API na porta efetivamente configurada:

```sh
atlas_agente="http://$(docker compose port agent 8080)"
curl -fsS "$atlas_agente/ready"
```

O LGTM persiste `/data` e `/var/tempo`, incluindo o WAL do live-store do Tempo 3. A subida migra
instalações antigas antes de recriar o contêiner e interrompe em caso de volumes conflitantes.
Para atualizar apenas a aplicação, use `docker compose up -d --no-deps --build --wait search-api agent`.
Se a senha do PostgreSQL divergir da configuração do volume existente, recupere a credencial
correspondente ou ajuste-a no banco preservando os dados.

**Tempo de instalação:** uma versão anterior foi medida em 450,16 s, com volumes novos,
imagens base locais e cache de build limpo. O cold start da versão final não foi repetido;
não se promete o mesmo tempo. Condições e versão em [validacao.json](evidence/integracao-20261208/validacao.json).

## Testes

```sh
cargo test --locked --workspace
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
docker compose --profile test build tests
docker compose --profile test run --rm --no-deps tests
```

Os testes de integração usam a pilha já iniciada, com PostgreSQL, OpenFGA, busca e LGTM reais e
modelo simulado localmente. O perfil `tests-real` chama o modelo pago e fica fora desses comandos.

Última validação, em 08/12/2026: **103 testes locais aprovados, 25 ignorados e 23 integrados aprovados**.
O teste OTLP foi repetido após corrigir a persistência do Tempo; trace, métrica e logs sobreviveram
à recriação controlada do LGTM. Clippy, fmt, ShellCheck, Compose e 14 cenários de alertas passaram.
Detalhes em [complemento.json](evidence/integracao-20261208/complemento.json).

## Interface de consulta

Abra a raiz do agente no navegador: `http://127.0.0.1:8080/` na porta padrão.
Se configurou outra porta, consulte `docker compose port agent 8080`.
Preencha **UUID do usuário** e **pergunta**, e clique em **Enviar**. O texto da resposta aparece na mesma tela.
Abrir a página não chama o modelo; enviar uma pergunta faz uma consulta paga.

Para obter um usuário sintético de cada equipe, sem chamar o modelo:

```sh
docker compose exec -T postgres psql -U atlas -d crm -c   "SELECT t.name AS equipe, u.email, u.id AS user_id FROM users u JOIN teams t ON t.id=u.team_id WHERE u.email LIKE 'usuario.t%.u01@example.invalid' ORDER BY t.name"
```

Troque o UUID para comparar o acesso às oportunidades. A interface usa o mesmo `POST /tasks`
e as mesmas verificações OpenFGA. O campo informa a identidade de demonstração; não implementa login.
Perguntas e respostas não são armazenadas pela página. Não há reenvio automático em falha de conexão.

## Carga e demo

O executor e a ferramenta de alertas são Rust. As análises auxiliares usam Python 3 e biblioteca
padrão para processar as evidências offline; seus testes de regressão integram o Cargo.

Os comandos abaixo **chamam o modelo pago**. Execute somente com orçamento autorizado.
O conjunto `piloto` tem cinco tarefas e `base` tem 25. Concorrência limita os pedidos HTTP em voo;
não representa uma taxa constante de requisições.

```sh
cargo build --locked --release -p carga
atlas_agente="http://$(docker compose port agent 8080)"
atlas_rodada="$(date -u +%Y%m%dT%H%M%SZ)"
target/release/carga --conjunto piloto --concorrencia 1 --saida "output/carga/${atlas_rodada}-c1" --agente "$atlas_agente"
target/release/carga --conjunto piloto --concorrencia 5 --saida "output/carga/${atlas_rodada}-c5" --agente "$atlas_agente"
```

Cada rodada grava manifesto antes dos envios, uma linha por conclusão e um resumo com cobertura do
consumo conhecido. Saídas existentes não são sobrescritas. `output/` fica fora do Git; evidências
selecionadas para a entrega são mantidas em `evidence/`.

Demo de três tarefas, com IDs de trace ao final:

```sh
atlas_porta="$(docker compose port agent 8080)"
AGENT_PORT="${atlas_porta##*:}" bash carga/demo.sh
```

## Observabilidade e operação

No Grafana, abra **Explore** e escolha `tempo`, `prometheus` ou `loki`. A porta padrão é `3000`;
`docker compose port lgtm 3000` mostra o endereço configurado. Os três alertas ficam em **Alerting → Atlas**.

- [Consultas para explorar os sinais](docs/consultas_demo.md).
- [SLIs, SLOs, alertas e limitações](docs/slo.md).
- [Comparação B1/A2/A3 e limites da análise](docs/antes_depois.md).
- [Tempo por etapa na linha de base](docs/tabela_etapas.md).

O registro operacional no PostgreSQL confirma aceitação antes da execução e conclusão antes da
resposta. Pendências vencidas após interrupção ficam com resultado e consumo desconhecidos.
As consultas abaixo não chamam o modelo:

```sh
docker compose exec -T agent agent --resumo-tarefas
docker compose exec -T agent agent --consultar-tarefa UUID_DO_X_REQUEST_ID
```

A coorte considera aceitações dos últimos 28 dias cujo prazo já venceu; falhas e desconhecidos
entram no denominador, usuários rejeitados ficam explicitamente excluídos e frações sem denominador
são `null`. `request_id` correlaciona execuções; não oferece idempotência nem reenvio seguro.

Para configurar notificações, preencha `SLACK_WEBHOOK_URL` no `.env` e execute
`bash scripts/configura_slack.sh`. O script configura o contato e a rota, sem enviar mensagem de teste.
O segredo fica no banco persistente do Grafana e pode ser visto por administradores; proteja esse volume.
A existência do contato não comprova entrega de notificação.

## Evidências e limites

| Diretório | Conteúdo |
|---|---|
| `evidence/e6` | Linha de base e traces brutos |
| `evidence/e7` | Análises e carga direta na busca |
| `evidence/e8` | Comparação histórica B1/A2 e variante A3 |
| `evidence/e9` | Regras e disparos históricos, anteriores à revisão atual |
| `evidence/e10` | Smoke tests e exportações históricas |
| `evidence/demo` | Demo histórica com falhas de autorização diagnosticadas |
| `evidence/integracao-20261208` | Validação técnica e persistência da pilha revisada |
| `evidence/validacao-real-20261208` | Três tarefas reais, consumo e correlação de telemetria |
| `evidence/revisao-relatorio-20261208` | 12 tarefas reais de conteúdo e três de isolamento; comparação com o CRM |

Dados brutos e análises são preservados para conferir os resultados. Tabelas derivadas antigas
foram retiradas; as apresentações atualizadas estão em `docs/`. O [WORKLOG](WORKLOG.md) registra decisões,
uso de IA, autorizações e histórico; seções antigas descrevem o estado da época, não instruções atuais.

- A revisão de conteúdo atual comparou 12 respostas reais com o CRM: quatro consultas vazias consistentes,
  duas respostas com associações incorretas de campos e quatro pedidos multipágina com cobertura parcial.
  Foi uma revisão assistida por IA, não avaliação humana independente nem prova de qualidade histórica antes/depois.
  `stop` e `length` descrevem somente o término técnico da resposta.
- A busca não ordena por valor; novas páginas dependem de solicitação explícita.
- Consumo ausente não é zero. Soma conhecida parcial não representa a fatura total do provedor.
- Métricas podem perder incrementos antes da exportação; a coorte persistida é a referência de auditoria.
- O p95 do alerta é interpolado em buckets; os percentis offline usam outro método, identificado nas análises.
- As amostras do experimento não demonstram 28 dias de conformidade com SLOs nem efeito causal.
- Métricas incluem tráfego de teste, sem rótulo de concorrência.
- Retenção: métricas 30 dias; traces e logs 14 dias; registros operacionais finalizados 35 dias. Persistência não é backup.
- Relatório final concluído em [REPORT.md](REPORT.md) e no PDF de entrega. O cold start da versão final não foi repetido.
