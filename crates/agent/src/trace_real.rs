// Testes de telemetria de ponta a ponta, contra o LGTM e a search-api REAIS do Compose.
// O modelo é FALSO: nenhum custo. Só roda no serviço `tests`, que está na rede interna.
//
//   docker compose --profile test run --rm tests
//
// `telemetry::init` instala o subscriber global, que só pode existir uma vez por processo.
// Por isso todos os cenários rodam numa única sessão, num só teste.

use std::time::Duration;

use opentelemetry::trace::TraceContextExt;
use tracing::Instrument;
use tracing_opentelemetry::OpenTelemetrySpanExt;
use uuid::Uuid;

use crate::agente::{self, Estado, Execucao, Status};
use crate::config::config_de_teste;
use crate::isolamento::usuario_do_seed;
use crate::testes::sobe_modelo_falso;

// Cria o span da tarefa como http.rs faz e devolve, junto, o trace_id para consulta.
async fn tarefa(estado: &Estado, usuario: Uuid, pergunta: &str) -> (Execucao, String) {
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
    let trace_id = span.context().span().span_context().trace_id().to_string();
    let exec = agente::executar(estado, usuario, pergunta)
        .instrument(span)
        .await;
    (exec, trace_id)
}

// Consulta o Loki pelo corpo de uma linha de log, com janela explícita de uma hora.
// A URL vai codificada: o reqwest deste projeto não tem o recurso `query`.
// Consulta: {service_name="agent"} |= "log sem shutdown"
async fn linhas_no_loki_com_texto() -> Result<usize, reqwest::Error> {
    let agora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let inicio = agora.saturating_sub(3_600_000_000_000);
    let url = format!(
        "http://lgtm:3100/loki/api/v1/query_range?query=%7Bservice_name%3D%22agent%22%7D%20%7C%3D%20%22log%20sem%20shutdown%22&start={inicio}&end={agora}&limit=10"
    );
    let resposta: serde_json::Value = reqwest::get(url).await?.json().await?;
    let linhas = resposta["data"]["result"]
        .as_array()
        .map(|streams| {
            streams
                .iter()
                .map(|s| s["values"].as_array().map_or(0, Vec::len))
                .sum()
        })
        .unwrap_or(0);
    Ok(linhas)
}

#[tokio::test]
#[ignore = "integração de telemetria: exige LGTM e search-api do Compose (serviço tests)"]
async fn integracao_telemetria_no_compose() {
    let url_busca = std::env::var("SEARCH_API_URL").expect("SEARCH_API_URL");
    let url_banco = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let telemetria = telemetry::init("agent").expect("telemetria");

    let pool = sqlx::PgPool::connect(&url_banco).await.expect("PostgreSQL");
    let usuario = usuario_do_seed(&pool, "usuario.t01.u01@example.invalid").await;
    let modelo = sobe_modelo_falso().await;
    let estado = Estado {
        http: reqwest::Client::new(),
        config: config_de_teste(&format!("{modelo}/api/v1"), &url_busca),
    };

    // Cenário 1: tarefas com o falso contra a busca real. Duas em sequência, duas simultâneas.
    let (a, trace_a) = tarefa(&estado, usuario, "TODOS quais são as oportunidades?").await;
    let (b, trace_b) = tarefa(&estado, usuario, "TODOS liste de novo").await;
    let ((c, trace_c), (d, trace_d)) = tokio::join!(
        tarefa(&estado, usuario, "TODOS simultânea um"),
        tarefa(&estado, usuario, "TODOS simultânea dois"),
    );
    for exec in [&a, &b, &c, &d] {
        assert_eq!(exec.status, Status::Ok);
        assert!(exec.contagem.buscas >= 1, "cada tarefa chama a busca");
    }
    println!("trace_id_sequencial_1={trace_a}");
    println!("trace_id_sequencial_2={trace_b}");
    println!("trace_id_simultanea_1={trace_c}");
    println!("trace_id_simultanea_2={trace_d}");

    // Cenário 2: privacidade. Marcadores sintéticos na pergunta e num filtro que chega à busca.
    // O evento de controle é exportado de propósito, para provar que a busca nos sinais acha algo.
    let (marcada, trace_marcada) = tarefa(&estado, usuario, "MARCA-PERGUNTA-0a9b MARCADOR").await;
    assert_eq!(marcada.status, Status::Ok);
    let controle = tracing::info_span!("teste.controle", "controle" = "MARCA-CONTROLE-6f0e");
    controle.in_scope(|| tracing::info!(controle = "MARCA-CONTROLE-6f0e", "evento de controle"));
    drop(controle);
    println!("trace_id_marcadores={trace_marcada}");

    // Cenário 3: erro real e barato. A busca aponta para um endereço que não existe. A tarefa
    // falha e o trace registra o erro, para a consulta por status=error ter o que encontrar.
    let sem_busca = Estado {
        http: reqwest::Client::new(),
        config: config_de_teste(
            &format!("{modelo}/api/v1"),
            "http://busca-inexistente.invalid:9",
        ),
    };
    let (erro, trace_erro) = tarefa(&sem_busca, usuario, "TODOS busca parada").await;
    assert_ne!(erro.status, Status::Ok);
    println!("trace_id_erro={trace_erro}");

    // Cenário 4: diagnóstico. Um log emitido com o processo vivo, sem `shutdown`, deve chegar
    // ao Loki dentro de alguns segundos.
    tracing::info!("log sem shutdown");
    tokio::time::sleep(Duration::from_secs(8)).await;
    match linhas_no_loki_com_texto().await {
        Ok(n) => println!("linhas_no_loki_sem_shutdown={n}"),
        Err(erro) => println!("consulta_loki_falhou={}", erro.is_connect()),
    }

    // Falhas de exportação contadas pelo detector, antes e depois do shutdown.
    for (indice, sinal) in telemetry::falhas::SINAIS.iter().enumerate() {
        println!(
            "falhas_antes_{sinal}={}",
            telemetry::falhas::contagem(indice)
        );
    }
    // O lote de exportação é descarregado antes de sair.
    telemetria.shutdown();
    for (indice, sinal) in telemetry::falhas::SINAIS.iter().enumerate() {
        println!(
            "falhas_depois_{sinal}={}",
            telemetry::falhas::contagem(indice)
        );
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
}
