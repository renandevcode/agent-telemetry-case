# Case Dados & IA Atlas: telemetria de um agente de CRM

Sistema pequeno em Rust com três componentes reais: um agente que usa tool calling com um modelo de IA, uma API de busca com PostgreSQL e autorização por OpenFGA, e a telemetria (traces, métricas e logs) dessas operações.

**Estado atual:** etapa E0 documental. Ainda não há código de aplicação, serviços nem Compose. Plano completo em `Plano_Desenvolvimento_Case_Atlas.md`; decisões, pendências e registro de tempo e uso de IA em `WORKLOG.md`.

## Configuração

Copie `.env.example` para `.env` e preencha localmente. O `.env` nunca é versionado.

| Variável | Uso |
|---|---|
| `OPENROUTER_API_KEY` | Chave do OpenRouter. Lida do ambiente pela aplicação, sem ser impressa em logs ou erros. Configure um limite de crédito na própria chave. |

Outras variáveis (por exemplo, a chave HMAC do cursor e as do banco) serão adicionadas em `.env.example` conforme forem implementadas.

## Modelo e endpoint

- Modelo: Mistral Small 4, `mistralai/mistral-small-2603`, via OpenRouter. Escolhido e aprovado pelo autor; a validação operacional ocorre no piloto.
- Requisições fixam o provedor com `provider.only` = `mistral/zdr`, `allow_fallbacks: false` e `require_parameters: true`.
- Raciocínio desligado com `reasoning.effort: "none"`.

**Limitação de verificação do endpoint:** a fixação é enviada na requisição, mas a resposta da API informa só o provedor (`Mistral`), não a tag do endpoint efetivo. A consulta de geração pelo ID (`GET /api/v1/generation`) também não traz a tag. Portanto, a confirmação do endpoint efetivo não é possível pela resposta. Por isso o relatório declara o provedor como verificado e a tag como fixada na requisição, não como comprovada.

## Limitações conhecidas

- A chave verificada em 27/11/2026 é de conta gratuita (`is_free_tier`). O limite de gasto da chave é definido no painel do OpenRouter.
- Ainda não há código de aplicação, testes nem execução via Docker Compose.
