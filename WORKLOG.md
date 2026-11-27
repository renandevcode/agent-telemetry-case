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
- [ ] E1 a E10: não iniciadas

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
- Autorizar, ou não, a limpeza de cache de build e imagens do Docker, para liberar espaço antes da E1.
- Informar horas disponíveis, marcos e a data de apresentação.
- Confirmar o primeiro commit. Push só com confirmação explícita.

## Tempo e uso de IA

- Tempo real: não registrado. Renan informa as horas reais; não estimar retroativamente.
- Uso de IA: sessões de 27/11/2026 com Claude Code, para leitura das fontes, pesquisa de documentação oficial, revisão do plano e criação dos documentos da E0. As decisões e a revisão final são de Renan.

## Verificações da E0

- API pública do OpenRouter: endpoints do Mistral Small 4 (re-verificados em 27/11/2026), parâmetros suportados e preços de referência.
- `cargo --version` e `rustc --version` executados após a instalação.
- `git config --local --list`: identidade e remoto como decididos. `git config --global` inalterado.
- `git check-ignore`: `case_atlas/` ignorado pelo repositório externo.
- `git check-ignore -v .env`: ignorado por `.gitignore:2`. `.dockerignore` lista `.env`. `git status --ignored` mostra `.env` como ignorado e não rastreado.
- Chamada real ao `mistralai/mistral-small-2603` (27/11/2026), uma única, com `temperature` 0, `seed` 42, `max_tokens` 16, `reasoning.effort` none, `provider.only` = `mistral/zdr`, `allow_fallbacks` false, `require_parameters` true:
  - HTTP 200, `finish_reason` stop, conteúdo `ok`.
  - Provedor efetivo: `Mistral`, status 200, latência do provedor 363 ms, região de dados `global`. A consulta `GET /api/v1/generation` traz um `endpoint_id` (UUID), mas a listagem pública de endpoints não traz esse UUID, então a tag `zdr` não foi comprovada pela resposta. A fixação por `provider.only` foi aceita e não houve fallback; a confirmação exata da tag fica como pendência.
  - Usage: prompt 24, completion 2, total 26, cached_tokens 0, cache_write_tokens 0, reasoning_tokens 0.
  - Custo informado pelo provedor: US$ 0,0000048. Conferência: 24 × 0,15/M + 2 × 0,60/M = US$ 0,0000048, batendo com a fórmula.
  - Raciocínio: `reasoning_tokens` 0 e campo `reasoning` ausente na mensagem. Raciocínio desligado nesta chamada.
  - Limite da chave lido por `GET /api/v1/key`: US$ 50, uso US$ 0 antes da chamada, `is_free_tier` true. Não há API para alterar o limite com esta chave.
  - Saída bruta da chamada guardada fora do repositório, em scratchpad. Não versionada.
- Decisão do Mistral Small 4: confirmada por Renan na mensagem de 27/11/2026, "o modelo já foi escolhido e aprovado por mim". Não é provisória.
