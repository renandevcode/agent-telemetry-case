// Testes de telemetria do agente. Não gastam crédito nem usam rede externa: capturam em
// memória o que sairia para o Grafana e conferem a árvore de spans, o contexto de trace, as
// métricas, a lista de permissão e a ausência de marcadores sensíveis.
//
// O modelo e a busca são os falsos de `testes.rs`. Isso é teste de desenvolvimento, não o
// experimento: a prova com o modelo real fica no WORKLOG.

use std::time::Duration;

use opentelemetry::trace::{SpanId, Status};
use opentelemetry_sdk::trace::SpanData;
use telemetry::captura::Captura;
use tracing::Instrument;
use uuid::Uuid;

use crate::agente::{self, Estado, Execucao, Status as StatusTarefa};
use crate::testes::{TRACEPARENTS, busca_no_falso, estado_com, trava, usuario};

// Roda a tarefa dentro de um span `agent.task` criado do mesmo jeito que em http.rs.
async fn tarefa(estado: &Estado, pergunta: &str) -> Execucao {
    let span = tracing::info_span!(
        "agent.task",
        "ops.category" = "task",
        "task.id" = %Uuid::new_v4(),
        "task.status" = tracing::field::Empty,
        "task.llm_calls" = tracing::field::Empty,
        "task.search_calls" = tracing::field::Empty,
        "task.retries" = tracing::field::Empty,
        "otel.status_code" = tracing::field::Empty
    );
    agente::executar(estado, usuario(), pergunta)
        .instrument(span)
        .await
}

fn filhos<'a>(spans: &'a [SpanData], pai: &SpanData, nome: &str) -> Vec<&'a SpanData> {
    spans
        .iter()
        .filter(|s| s.parent_span_id == pai.span_context.span_id() && s.name == nome)
        .collect()
}

fn unico<'a>(spans: &'a [SpanData], nome: &str) -> &'a SpanData {
    let achados: Vec<&SpanData> = spans.iter().filter(|s| s.name == nome).collect();
    assert_eq!(achados.len(), 1, "esperado um span {nome}");
    achados[0]
}

fn atributo(span: &SpanData, chave: &str) -> Option<String> {
    span.attributes
        .iter()
        .find(|kv| kv.key.as_str() == chave)
        .map(|kv| kv.value.to_string())
}

fn com_erro(span: &SpanData) -> bool {
    matches!(span.status, Status::Error { .. })
}

#[tokio::test]
async fn arvore_da_tarefa_com_busca_fica_num_trace_so() {
    let _trava = trava().await;
    let (captura, _guarda) = Captura::iniciar();
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;

    let exec = tarefa(&estado, "Quais propostas?").await;
    assert_eq!(exec.status, StatusTarefa::Ok);

    let spans = captura.spans.get_finished_spans().expect("spans");
    let raiz = unico(&spans, "agent.task");
    let trace = raiz.span_context.trace_id();
    assert!(
        spans.iter().all(|s| s.span_context.trace_id() == trace),
        "todos os spans da tarefa devem estar no mesmo trace"
    );

    // Duas tentativas ao modelo, cada uma filha da tarefa; uma ferramenta; uma busca dentro dela.
    let modelo = filhos(&spans, raiz, "llm.call");
    assert_eq!(modelo.len(), 2, "duas tentativas ao modelo");
    let ferramenta = filhos(&spans, raiz, "tool.search_records");
    assert_eq!(ferramenta.len(), 1, "uma chamada de ferramenta");
    assert_eq!(filhos(&spans, ferramenta[0], "search.request").len(), 1);

    // Uso conhecido do falso (100 entrada, 20 saída por resposta) aparece nos spans.
    assert_eq!(
        atributo(modelo[0], "llm.tokens_entrada").as_deref(),
        Some("100")
    );
    assert_eq!(
        atributo(modelo[0], "llm.tokens_saida").as_deref(),
        Some("20")
    );
    assert_eq!(atributo(raiz, "task.status").as_deref(), Some("ok"));
    assert_eq!(atributo(raiz, "task.llm_calls").as_deref(), Some("2"));
    assert!(!com_erro(raiz), "tarefa concluída não é erro");

    // Logs da tarefa levam o trace_id e o span_id do contexto em que foram emitidos.
    let logs = captura.logs.get_emitted_logs().expect("logs");
    assert!(
        logs.iter().any(|l| l
            .record
            .trace_context()
            .is_some_and(|c| c.trace_id == trace && c.span_id == raiz.span_context.span_id())),
        "algum log deve carregar o trace_id e o span_id da tarefa"
    );
}

#[tokio::test]
async fn falha_e_retry_aparecem_na_etapa_certa() {
    let _trava = trava().await;
    let (captura, _guarda) = Captura::iniciar();
    let antes = captura.soma("atlas.retentativas", Some(("retry.target", "llm")));
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |c| c.espera_base = Duration::from_millis(1)).await;

    let exec = tarefa(&estado, "TRANSITORIO").await;
    assert_eq!(exec.status, StatusTarefa::FalhaDependencia);

    let spans = captura.spans.get_finished_spans().expect("spans");
    let raiz = unico(&spans, "agent.task");
    assert!(
        com_erro(raiz),
        "dependência indisponível é erro operacional"
    );

    // Três tentativas ao modelo (uma inicial e duas retentativas), todas com erro no span.
    let modelo = filhos(&spans, raiz, "llm.call");
    assert_eq!(modelo.len(), 3);
    for tentativa in &modelo {
        assert!(com_erro(tentativa), "cada tentativa falha");
        assert_eq!(
            atributo(tentativa, "llm.outcome").as_deref(),
            Some("erro_transitorio")
        );
    }
    // As esperas são filhas da tarefa, não de uma tentativa.
    let esperas = filhos(&spans, raiz, "retry.wait");
    assert_eq!(esperas.len(), 2, "uma espera por retentativa");
    assert!(
        esperas
            .iter()
            .all(|e| atributo(e, "retry.target").as_deref() == Some("llm"))
    );

    // A métrica de retentativas soma as duas.
    let depois = captura.soma("atlas.retentativas", Some(("retry.target", "llm")));
    assert_eq!(depois - antes, 2.0);
}

#[tokio::test]
async fn duas_tarefas_simultaneas_tem_traces_distintos() {
    let _trava = trava().await;
    let (captura, _guarda) = Captura::iniciar();
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;

    // As duas rodam na mesma thread, intercaladas em cada `.await`. Um `span.enter()` vazaria
    // o span de uma para a outra; com `.instrument` cada filho segue o pai certo.
    let (a, b) = tokio::join!(
        tarefa(&estado, "Quais propostas?"),
        tarefa(&estado, "Outra pergunta?")
    );
    assert_eq!(a.status, StatusTarefa::Ok);
    assert_eq!(b.status, StatusTarefa::Ok);

    let spans = captura.spans.get_finished_spans().expect("spans");
    let raizes: Vec<&SpanData> = spans.iter().filter(|s| s.name == "agent.task").collect();
    assert_eq!(raizes.len(), 2);
    assert_ne!(
        raizes[0].span_context.trace_id(),
        raizes[1].span_context.trace_id(),
        "tarefas simultâneas têm traces distintos"
    );
    for filho in &spans {
        if filho.parent_span_id == SpanId::INVALID {
            continue;
        }
        if let Some(pai) = spans
            .iter()
            .find(|p| p.span_context.span_id() == filho.parent_span_id)
        {
            assert_eq!(
                filho.span_context.trace_id(),
                pai.span_context.trace_id(),
                "{} deve estar no trace do pai {}",
                filho.name,
                pai.name
            );
        }
    }
}

#[tokio::test]
async fn traceparent_da_tarefa_chega_a_busca_como_pai_do_pedido() {
    let _trava = trava().await;
    let (captura, _guarda) = Captura::iniciar();
    TRACEPARENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;

    let exec = tarefa(&estado, "Quais propostas?").await;
    assert_eq!(exec.status, StatusTarefa::Ok);

    let spans = captura.spans.get_finished_spans().expect("spans");
    let raiz = unico(&spans, "agent.task");
    let pedido = unico(&spans, "search.request");
    let recebidos = TRACEPARENTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    assert_eq!(recebidos.len(), 1, "uma chamada à busca");
    // Formato W3C: versão-trace_id-span_id-flags. O span_id é o do span do pedido de busca.
    let partes: Vec<&str> = recebidos[0].split('-').collect();
    assert_eq!(partes[1], raiz.span_context.trace_id().to_string());
    assert_eq!(partes[2], pedido.span_context.span_id().to_string());
}

#[tokio::test]
async fn marcadores_sensiveis_nao_saem_em_nenhum_sinal() {
    let _trava = trava().await;
    let (captura, _guarda) = Captura::iniciar();
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |c| c.espera_base = Duration::from_millis(1)).await;
    let pergunta = "MARCA-PERGUNTA-0a9b";

    // Sucesso com filtro e registro marcados; erro de busca com corpo marcado; erro do modelo
    // com corpo marcado. Os três caminhos de erro também não podem vazar.
    let sucesso = tarefa(&estado, &format!("{pergunta} MARCADOR")).await;
    let erro_busca = tarefa(&estado, &format!("{pergunta} ERRO500")).await;
    let erro_modelo = tarefa(&estado, &format!("{pergunta} ERRO400")).await;
    assert_eq!(sucesso.status, StatusTarefa::Ok);
    assert_eq!(erro_busca.status, StatusTarefa::FalhaDependencia);
    assert_eq!(erro_modelo.status, StatusTarefa::FalhaDependencia);

    let texto = captura.texto_exportado();
    for marcador in [
        pergunta,
        "MARCA-FILTRO-5c2d",
        "ERRO500-5c2d",
        "MARCA-CRM-8e4f",
        "MARCA-RESPOSTA-4f8a",
        "00000000-0000-0000-0000-000000000002",
        "MARCA-ERRO-BUSCA-1a2b",
        "MARCA-ERRO-MODELO-3d7c",
    ] {
        assert!(
            !texto.contains(marcador),
            "marcador {marcador} saiu na telemetria"
        );
    }
    assert!(!texto.contains(&usuario().to_string()));

    let fora = captura.chaves_fora_da_lista();
    assert!(
        fora.is_empty(),
        "chaves fora da lista de permissão: {fora:?}"
    );
}

// Controle positivo: a varredura acha um marcador que foi de fato exportado. Sem isto, a
// ausência de marcadores no teste acima poderia ser falso negativo da própria varredura.
#[tokio::test]
async fn varredura_acha_marcador_controle_exportado() {
    let _trava = trava().await;
    let (captura, _guarda) = Captura::iniciar_sem_filtro();
    tracing::info_span!("teste.controle", "controle" = "MARCA-CONTROLE-6f0e")
        .in_scope(|| tracing::info!(controle = "MARCA-CONTROLE-6f0e", "controle"));
    assert!(captura.texto_exportado().contains("MARCA-CONTROLE-6f0e"));
}

#[tokio::test]
async fn fronteira_de_exportacao_bloqueia_atributos_e_logs_fora_do_contrato() {
    use opentelemetry::{KeyValue, global};
    let _trava = trava().await;
    let (captura, _guarda) = Captura::iniciar();
    tracing::info_span!(
        "teste.fronteira",
        "task.status" = "ok",
        "otel.name" = "MARCA-NOME-LIVRE",
        "otel.status_description" = "MARCA-ERRO-LIVRE",
        "question" = "MARCA-DADO-PROIBIDO"
    )
    .in_scope(|| {
        tracing::info!(question = "MARCA-DADO-PROIBIDO", "tarefa concluída");
        tracing::info!("MARCA-MENSAGEM-LIVRE");
        tracing::info!("tarefa concluída");
    });
    global::meter("teste")
        .u64_counter("atlas.teste.privacidade")
        .build()
        .add(
            1,
            &[
                KeyValue::new("question", "MARCA-DADO-PROIBIDO"),
                KeyValue::new("task.status", "ok"),
            ],
        );
    let texto = captura.texto_exportado();
    assert!(!texto.contains("MARCA-DADO-PROIBIDO"));
    assert!(!texto.contains("MARCA-MENSAGEM-LIVRE"));
    assert!(!texto.contains("MARCA-NOME-LIVRE"));
    assert!(!texto.contains("MARCA-ERRO-LIVRE"));
    assert_eq!(captura.soma("atlas.teste.privacidade", None), 1.0);
    let logs = captura.logs.get_emitted_logs().expect("logs");
    assert_eq!(logs.len(), 1, "só o evento dentro do contrato deve sair");
    assert!(logs[0].record.trace_context().is_some());
    assert!(captura.chaves_fora_da_lista().is_empty());
}

#[tokio::test]
#[ignore = "integração sem modelo pago: requer search-api, PostgreSQL e OpenFGA com seed"]
async fn privacidade_do_agente_com_busca_real_e_modelo_local() {
    let _trava = trava().await;
    let url = std::env::var("SEARCH_API_URL").expect("SEARCH_API_URL");
    let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").expect("DATABASE_URL"))
        .await
        .expect("PostgreSQL");
    let usuario =
        crate::isolamento::usuario_do_seed(&pool, "usuario.t01.u01@example.invalid").await;
    let estado = estado_com(&url, |_| {}).await;
    let (captura, _guarda) = Captura::iniciar();
    let pergunta = "TODOS MARCA-PERGUNTA-REAL";
    let exec = agente::executar(&estado, usuario, pergunta)
        .instrument(tracing::info_span!("agent.task", "ops.category" = "task"))
        .await;
    assert_eq!(exec.status, StatusTarefa::Ok);
    assert!(
        !exec.contagem.ids_devolvidos.is_empty(),
        "precisa receber CRM real"
    );
    let texto = captura.texto_exportado();
    for proibido in [
        pergunta.to_string(),
        usuario.to_string(),
        exec.resposta.expect("resposta final"),
    ]
    .into_iter()
    .chain(exec.contagem.ids_devolvidos.iter().map(ToString::to_string))
    {
        assert!(
            !texto.contains(&proibido),
            "dado privado exportado pelo agente"
        );
    }
    assert!(captura.chaves_fora_da_lista().is_empty());
    assert!(!captura.logs.get_emitted_logs().expect("logs").is_empty());
    // O outro processo é auditado pelo teste privacidade_dos_tres_sinais da search-api.
}

#[tokio::test]
async fn contador_final_distingue_truncamento_de_chamadas_intermediarias_e_falhas() {
    let _trava = trava().await;
    let (captura, _guarda) = Captura::iniciar();
    let antes = captura.soma("atlas.resposta.final", None);
    let truncadas = captura.soma(
        "atlas.resposta.final",
        Some(("llm.finish_reason", "length")),
    );
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |c| c.espera_base = Duration::from_millis(1)).await;
    assert_eq!(tarefa(&estado, "TRUNCADA").await.status, StatusTarefa::Ok);
    assert_eq!(
        tarefa(&estado, "ERRO400").await.status,
        StatusTarefa::FalhaDependencia
    );
    assert_eq!(captura.soma("atlas.resposta.final", None) - antes, 1.0);
    assert_eq!(
        captura.soma(
            "atlas.resposta.final",
            Some(("llm.finish_reason", "length"))
        ) - truncadas,
        1.0
    );
}

#[tokio::test]
async fn metricas_de_tarefa_tokens_e_custo_conferem_com_o_uso_do_falso() {
    let _trava = trava().await;
    let (captura, _guarda) = Captura::iniciar();
    let tarefas_antes = captura.soma("atlas.tarefa.total", Some(("task.status", "ok")));
    let entrada_antes = captura.soma("atlas.llm.tokens", Some(("llm.token_tipo", "entrada")));
    let saida_antes = captura.soma("atlas.llm.tokens", Some(("llm.token_tipo", "saida")));
    let custo_antes = captura.soma("atlas.llm.custo_usd", None);
    let finais_antes = captura.soma("atlas.resposta.final", None);
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |_| {}).await;

    let exec = tarefa(&estado, "Quais propostas?").await;
    assert_eq!(exec.status, StatusTarefa::Ok);
    assert_eq!(
        captura.soma("atlas.resposta.final", None) - finais_antes,
        1.0,
        "duas chamadas ao modelo produzem uma só resposta final"
    );

    // Duas respostas do falso: 100 e 20 tokens cada, e custo 0,0001 cada.
    assert_eq!(
        captura.soma("atlas.tarefa.total", Some(("task.status", "ok"))) - tarefas_antes,
        1.0
    );
    assert_eq!(
        captura.soma("atlas.llm.tokens", Some(("llm.token_tipo", "entrada"))) - entrada_antes,
        200.0
    );
    assert_eq!(
        captura.soma("atlas.llm.tokens", Some(("llm.token_tipo", "saida"))) - saida_antes,
        40.0
    );
    let custo = captura.soma("atlas.llm.custo_usd", None) - custo_antes;
    assert!((custo - 0.0002).abs() < 1e-9, "custo somado: {custo}");

    // Duração por tarefa e por tentativa existem, com o atributo de tarefa.
    let nomes = captura.atributos_de_metricas();
    assert!(
        nomes
            .iter()
            .any(|(n, k, v)| n == "atlas.tarefa.duracao" && k == "ops.category" && v == "task")
    );
    assert!(
        nomes
            .iter()
            .any(|(n, k, _)| n == "atlas.llm.duracao" && k == "llm.outcome")
    );
}

#[tokio::test]
async fn cobertura_distingue_zero_ausencia_erro_e_deadline() {
    let _trava = trava().await;
    let (captura, _guarda) = Captura::iniciar();
    let disponiveis = || {
        captura.soma(
            "atlas.llm.uso_cobertura",
            Some(("uso.disponibilidade", "disponivel")),
        )
    };
    let ausentes = || {
        captura.soma(
            "atlas.llm.uso_cobertura",
            Some(("uso.disponibilidade", "indisponivel")),
        )
    };
    let d = disponiveis();
    let a = ausentes();
    {
        // Zero é dado conhecido, enquanto custo ausente permanece indisponível.
        let mut tentativa = crate::metricas::CoberturaTentativa::nova();
        tentativa.resultado = "ok";
        tentativa.uso = crate::openrouter::Uso {
            tokens_entrada: Some(0),
            tokens_saida: Some(0),
            tokens_cache: Some(0),
            tokens_raciocinio: Some(0),
            custo: None,
        };
    }
    assert_eq!(disponiveis() - d, 4.0);
    assert_eq!(ausentes() - a, 1.0);
    let busca = busca_no_falso().await;
    let estado = estado_com(&busca, |c| c.timeout_total = Duration::from_millis(40)).await;
    let interrompidas = captura.soma(
        "atlas.llm.uso_cobertura",
        Some(("llm.outcome", "interrompida")),
    );
    let exec = tarefa(&estado, "LENTO").await;
    assert_eq!(exec.status, StatusTarefa::TimeoutTotal);
    assert_eq!(exec.contagem.totais.custo, None);
    assert_eq!(
        captura.soma(
            "atlas.llm.uso_cobertura",
            Some(("llm.outcome", "interrompida"))
        ) - interrompidas,
        5.0
    );
    let erros = captura.soma(
        "atlas.llm.uso_cobertura",
        Some(("llm.outcome", "erro_permanente")),
    );
    assert_eq!(
        tarefa(&estado, "ERRO400").await.status,
        StatusTarefa::FalhaDependencia
    );
    assert_eq!(
        captura.soma(
            "atlas.llm.uso_cobertura",
            Some(("llm.outcome", "erro_permanente"))
        ) - erros,
        5.0
    );
    assert!(captura.chaves_fora_da_lista().is_empty());
}

#[tokio::test]
async fn ciclo_local_libera_em_andamento_sem_inventar_conclusao() {
    let _trava = trava().await;
    let (captura, _guarda) = Captura::iniciar();
    let ativos = captura.soma("atlas.tarefa.em_andamento", None);
    let aceitas = captura.soma("atlas.tarefa.aceitas", None);
    let concluidas = captura.soma("atlas.tarefa.finalizadas", None);
    let sem_final = captura.soma("atlas.tarefa.finalizacao_nao_confirmada", None);
    {
        let _ciclo = crate::metricas::TarefaAceita::nova();
        assert_eq!(
            captura.soma("atlas.tarefa.em_andamento", None),
            ativos + 1.0
        );
    }
    assert_eq!(captura.soma("atlas.tarefa.em_andamento", None), ativos);
    assert_eq!(captura.soma("atlas.tarefa.finalizadas", None), concluidas);
    assert_eq!(
        captura.soma("atlas.tarefa.finalizacao_nao_confirmada", None),
        sem_final + 1.0
    );
    {
        let mut ciclo = crate::metricas::TarefaAceita::nova();
        ciclo.concluir("ok", 0.01);
    }
    assert_eq!(captura.soma("atlas.tarefa.aceitas", None), aceitas + 2.0);
    assert_eq!(captura.soma("atlas.tarefa.em_andamento", None), ativos);
    assert_eq!(
        captura.soma("atlas.tarefa.finalizadas", None),
        concluidas + 1.0
    );
    assert_eq!(
        captura.soma("atlas.tarefa.finalizacao_nao_confirmada", None),
        sem_final + 1.0
    );
}
