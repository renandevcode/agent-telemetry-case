// Trace de ponta a ponta com exportação OTLP REAL para o LGTM, busca REAL (search-api do
// Compose) e modelo FALSO. Sem custo. É `#[ignore]` e roda no serviço `tests` do Compose,
// porque só ali o LGTM e a search-api estão na rede:
//
//   docker compose --profile test run --rm tests
//
// Imprime o trace_id de cada tarefa, para consulta no Tempo. Duas tarefas rodam ao mesmo
// tempo: cada uma precisa de um trace próprio.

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

#[tokio::test]
#[ignore = "integração de telemetria: exige LGTM e search-api do Compose (serviço tests)"]
async fn integracao_trace_ponta_a_ponta_com_modelo_falso() {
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

    // Privacidade no stack real: marcadores sintéticos na pergunta e num filtro que chega à
    // busca real. O evento de controle é exportado de propósito, para provar que a busca nos
    // sinais encontra algo quando ele existe.
    let (marcada, trace_marcada) = tarefa(&estado, usuario, "MARCA-PERGUNTA-0a9b MARCADOR").await;
    assert_eq!(marcada.status, Status::Ok);
    let controle = tracing::info_span!("teste.controle", "controle" = "MARCA-CONTROLE-6f0e");
    controle.in_scope(|| tracing::info!(controle = "MARCA-CONTROLE-6f0e", "evento de controle"));
    drop(controle);
    println!("trace_id_marcadores={trace_marcada}");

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

// Diagnóstico: um log emitido por um processo que ainda não encerrou chega ao Loki sem
// `shutdown`? Consulta o Loki antes de sair. Só roda sob demanda.
#[tokio::test]
#[ignore = "diagnóstico de logs: exige LGTM do Compose (serviço tests)"]
async fn diagnostico_log_sem_shutdown_chega_ao_loki() {
    let _telemetria = telemetry::init("sonda-sem-shutdown").expect("telemetria");
    tracing::info!(marca = "MARCA-SONDA-SEM-SHUTDOWN", "log sem shutdown");
    tokio::time::sleep(Duration::from_secs(8)).await;

    let agora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("relógio")
        .as_nanos();
    let inicio = agora - 3_600_000_000_000;
    // Consulta já codificada na URL (sem o recurso `query` do reqwest, que não está ligado).
    // `{service_name="sonda-sem-shutdown"}` codificado; início e fim são só dígitos.
    let url = format!(
        "http://lgtm:3100/loki/api/v1/query_range?query=%7Bservice_name%3D%22sonda-sem-shutdown%22%7D&start={inicio}&end={agora}&limit=10"
    );
    let resposta = reqwest::Client::new()
        .get(url)
        .send()
        .await
        .expect("Loki")
        .json::<serde_json::Value>()
        .await
        .expect("JSON do Loki");
    let linhas: usize = resposta["data"]["result"]
        .as_array()
        .map(|streams| {
            streams
                .iter()
                .map(|s| s["values"].as_array().map_or(0, Vec::len))
                .sum()
        })
        .unwrap_or(0);
    println!("linhas_no_loki_sem_shutdown={linhas}");
}

// Erro real e barato: a busca aponta para um endereço que não existe. A tarefa falha e o
// trace registra o erro. Serve para provar que consultas por status=error encontram algo.
#[tokio::test]
#[ignore = "integração de telemetria: exige LGTM do Compose (serviço tests)"]
async fn integracao_trace_com_busca_parada() {
    let telemetria = telemetry::init("agent").expect("telemetria");
    let url_banco = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = sqlx::PgPool::connect(&url_banco).await.expect("PostgreSQL");
    let usuario = usuario_do_seed(&pool, "usuario.t01.u01@example.invalid").await;
    let modelo = sobe_modelo_falso().await;
    let estado = Estado {
        http: reqwest::Client::new(),
        config: config_de_teste(
            &format!("{modelo}/api/v1"),
            "http://busca-inexistente.invalid:9",
        ),
    };
    let (exec, trace) = tarefa(&estado, usuario, "TODOS busca parada").await;
    assert_ne!(exec.status, Status::Ok);
    println!("trace_id_erro={trace}");
    telemetria.shutdown();
}
