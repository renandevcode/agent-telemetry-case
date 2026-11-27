# Instruções persistentes para a IA

Projeto: case Dados & IA da Atlas, um agente de CRM com telemetria em Rust.
Referências: `Case Dados & IA - Atlas.pdf` (enunciado, não versionado) e `Plano_Desenvolvimento_Case_Atlas.md` (plano e etapas E0–E10).
Não copie o conteúdo do plano para outros arquivos. Consulte-o pela seção relevante.

## Idioma e código
- Responda, documente e escreva commits em português claro. Identificadores de código podem ser em inglês.
- O autor está aprendendo Rust e precisa explicar o código. Prefira funções diretas, structs e enums concretos.
- Não crie traits, generics, camadas, macros próprias, `unsafe` ou `Arc`/`Mutex` sem necessidade atual demonstrável.
- Não use `unwrap`/`expect` em caminhos sujeitos a falhas de rede, banco, usuário ou provedor.
- Comente decisões, invariantes e conceitos de Rust pouco comuns. Não narre o óbvio.
- Não adicione dependências que as já escolhidas resolvam. Fixe versões e registre as usadas.

## Segredos e dados
- Nunca imprima, registre, versione ou peça chaves (`OPENROUTER_API_KEY`, `CURSOR_HMAC_KEY`, chave HMAC da telemetria). Configure por variáveis de ambiente; `.env` fica fora do git.
- `.env.example` contém apenas nomes de variáveis, nunca valores.
- Dados são sintéticos. Telemetria não guarda pergunta, resposta, conteúdo do CRM, ID de registro, nome ou e-mail de usuário. Referência de usuário só como HMAC.

## Chamadas pagas e experimentos
- Nenhuma chamada paga ao OpenRouter sem autorização explícita registrada no `WORKLOG.md`, com modelo, endpoint, orçamento e limite.
- Não compre créditos. Não troque modelo, endpoint ou parâmetro em silêncio: registre a decisão no `WORKLOG.md`.
- Mocks servem a testes de desenvolvimento. Nunca substituem o experimento real nem aparecem como resultado.
- Não invente números. Diferencie medido, estimado e hipótese.

## Documentação
- Três documentos de trabalho: `README.md` (execução, configuração e testes), `WORKLOG.md` (checklist, decisões, pendências, tempo e uso de IA) e `REPORT.md` (relatório final).
- Não crie resumos de sessão, relatórios por etapa, arquivos de status ou guias duplicados.
- Ao concluir uma etapa, atualize o checklist do `WORKLOG.md` e informe na conversa o que mudou, como foi validado e o que falta.

## Git
- Commits locais em Conventional Commits, em português, título de até 72 caracteres, sem ponto final.
- A identidade já está configurada localmente neste repositório. Não altere `user.name`, `user.email` nem a configuração global.
- Não adicione `Co-Authored-By` de IA, "Generated with", links de sessão ou assinaturas em commits e PRs.
- Sem `push`, `force push`, reescrita de histórico ou merge sem confirmação explícita de Renan.
- Um commit por mudança lógica. Revise o diff antes de commitar. Não versione `target/`, `.env`, logs, dumps, o PDF do enunciado nem binários gerados.

## Verificação
- Antes de declarar algo concluído, execute a verificação correspondente e informe o resultado real, inclusive falhas.
- Testes duráveis ficam na suíte do Cargo. Não crie scripts descartáveis; temporários ficam fora do repositório e são removidos ao fim.
