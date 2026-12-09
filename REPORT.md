# Telemetria de um agente de CRM

Renan | Case Dados & IA - Atlas | 8 de dezembro de 2026

Construí um agente em Rust com tool calling, Mistral Small via OpenRouter, busca em PostgreSQL e autorização por registro no OpenFGA. A base sintética contém 5.000 registros e 50 usuários em cinco times. Cada candidato é autorizado antes de voltar ao modelo; falha no OpenFGA interrompe a busca. OpenTelemetry correlaciona traces, métricas e logs. O PostgreSQL registra aceitações e conclusões; interrupções são reconciliadas como resultado desconhecido.

Medi tempo total e por etapa para localizar gargalos; chamadas, buscas, checagens e retentativas para explicar o trabalho; tokens, cache, custo informado e cobertura do consumo para analisar gastos. Ausência de uso não vira zero. A telemetria exclui pergunta, resposta, conteúdo do CRM e identificadores de usuário e registro.

## Medições e melhoria

Chamadas reais ao modelo via OpenRouter, com CRM sintético. Linha de base E6: 25 tarefas variadas por nível; c é a concorrência. Tempos de servidor em ms, por tarefa. p50 é a mediana; p95 usa posto mais próximo. A amostra é exploratória.

| **Etapa** | **c=1: p50 / p95** | **c=5: p50 / p95** |
| --- | --- | --- |
| Modelo | 3.420,5 / 7.430,1 | 3.422,7 / 7.316,6 |
| Busca | 112,8 / 1.253,4 | 122,9 / 589,9 |
| Autorização, dentro da busca | 107,1 / 1.224,9 | 118,5 / 573,8 |
| Banco, dentro da busca | 4,2 / 25,6 | 4,0 / 20,9 |
| Tarefa inteira | 3.582,2 / 8.486,8 | 3.580,3 / 8.090,5 |

O modelo concentrou 93-94% do tempo acumulado na E6; etapas aninhadas não são parcelas adicionais. A frequência de cortes motivou uma instrução de resposta curta, mantendo modelo e limite de 512 tokens. Na E8, B1 e A2 tiveram duas rodadas de 25 tarefas por nível, com as mesmas perguntas e ordem. Os números abaixo são históricos, anteriores ao registro durável.

| **Versão / carga** | **Sucessos / tarefas** | **Cliente: p50 / p95 (s)** | **Término natural / finais** |
| --- | --- | --- | --- |
| B1 / c=1 | 50/50 | 3,57 / 10,63 | 22/50 |
| A2 / c=1 | 50/50 | 2,84 / 4,32 | 50/50 |
| B1 / c=5 | 49/50 | 3,78 / 10,15 | 22/49 |
| A2 / c=5 | 50/50 | 3,03 / 4,69 | 48/50 |

As latências incluem sucessos; a B1 teve uma falha sem causa comprovada. Em 44 pares em c=1 e 43 em c=5, selecionados por contagens da busca, a duração média caiu 0,53 e 0,55 s, e o custo equivalente caiu 12% e 11%. Essa comparação usa preços fixos sem cache, não a cobrança efetiva; contagens iguais não garantem consultas idênticas. A entrada cresceu cerca de 73 e 97 tokens por tarefa. Menos cortes não comprova qualidade.

## SLOs e três alertas

Os SLOs propostos são: **sucesso ≥99%** e **sucesso em até 6 s ≥95%**, na coorte consolidada de aceitações em 28 dias, incluindo falhas e desconhecidos no denominador e excluindo usuários rejeitados; e **término natural ≥95%** das respostas finais. Autorização é invariante testada: zero registros fora da permissão.

**A1:** falhas confirmadas e desconhecidos reconciliados >14,4% dos términos elegíveis em 1 h e 5 min, com ≥20 na hora e tráfego nos 5 min, sustentados por 5 min. Operação consulta o registro e investiga dependências; 14,4 é o fator sobre o orçamento de erro de 1%. **A2:** p95 do executor entre sucessos >6 s em 10 min, com ≥5 sucessos, sustentado por 10 min. O responsável pelo agente separa modelo de busca. É diagnóstico, não o SLI da coorte. **A3:** finais truncadas >10% em 10 min, com ≥10 finais, por 5 min. O responsável pelo prompt verifica versão e limites; 10% separa B1 (54/99 cortes) de A2 (2/100).

## Validação atual com o provedor real

Executei 12 tarefas de conteúdo pela API do agente e três de isolamento com Mistral Small via OpenRouter, sem substituir o modelo por simuladores. As 15 concluíram com sucesso operacional; o custo informado pelo provedor foi de US$ 0,00760410. As 12 tarefas pela API tiveram aceite e conclusão persistidos. Nos três casos de isolamento, incluindo tentativa de burla, os 30 registros devolvidos respeitaram as permissões, conferidas no PostgreSQL.

Na revisão das respostas reais contra a base, as quatro consultas sem resultados foram consistentes com o CRM. Duas respostas associaram campos incorretamente; os quatro pedidos de todas as páginas tiveram cobertura parcial. Sucesso operacional e término natural não equivalem a correção e completude. Testes automatizados complementam estas medições reais.

Com mais tempo, priorizaria corrigir e ampliar a avaliação de conteúdo, comparando correção e cobertura antes/depois, e medir o custo da instrumentação em latência, recursos e volume de dados. Python processa as evidências salvas e gera análises estatísticas, pela simplicidade de implementação. Serviços e executor principal de carga são Rust.

Defini requisitos, arquitetura, regras de acesso e planejamento. Utilizei IA como apoio à codificação, aos testes e à investigação de problemas. Dediquei cerca de 23 horas ao projeto.
