// Testes de telemetria de ponta a ponta, contra o LGTM e a search-api REAIS do Compose.
// O modelo é FALSO: nenhum custo. Só roda no serviço `tests`, que está na rede interna.
//
//   docker compose --profile test run --rm tests
//
// `telemetry::init` instala o subscriber global, que só pode existir uma vez por processo.
// Por isso todos os cenários rodam numa única sessão, num só teste.

use std::time::Duration;

use opentelemetry::trace::TraceContextExt;
use tower::ServiceExt;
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
async fn linhas_no_loki_com_texto(trace_id: &str) -> Result<usize, reqwest::Error> {
    let agora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let inicio = agora.saturating_sub(3_600_000_000_000);
    let url = format!(
        "http://lgtm:3100/loki/api/v1/query_range?query=%7Bservice_name%3D%22agent%22%7D%20%7C%3D%20%22log%20sem%20shutdown%22%20%7C%20trace_id%3D%22{trace_id}%22&start={inicio}&end={agora}&limit=10"
    );
    let resposta: serde_json::Value = reqwest::get(url).await?.error_for_status()?.json().await?;
    assert_eq!(
        resposta["status"], "success",
        "consulta Loki deve funcionar"
    );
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
        registro: None,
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
    // O controle positivo usa uma mensagem do contrato, sem abrir exceção para texto privado.
    let (marcada, trace_marcada) = tarefa(&estado, usuario, "MARCA-PERGUNTA-0a9b MARCADOR").await;
    assert_eq!(marcada.status, Status::Ok);
    let controle = tracing::info_span!("ops.probe", "ops.category" = "infra");
    let trace_controle = controle
        .context()
        .span()
        .span_context()
        .trace_id()
        .to_string();
    controle.in_scope(|| tracing::info!("log sem shutdown"));
    drop(controle);
    println!("trace_id_marcadores={trace_marcada}");

    // Caminho HTTP com registro durável, busca real e o modelo local acima.
    let pedido = Uuid::new_v4();
    let mut estado_http = estado.clone();
    let registro = crate::registro::Registro::conectar(&url_banco)
        .await
        .expect("registro migrado");
    estado_http.registro = Some(registro.clone());
    let resposta = crate::http::rotas(estado_http)
        .oneshot(
            axum::http::Request::post("/tasks")
                .header("content-type", "application/json")
                .header("x-request-id", pedido.to_string())
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "user_id": usuario, "question": "TODOS integração durável"
                    })
                    .to_string(),
                ))
                .expect("pedido HTTP"),
        )
        .await
        .expect("resposta HTTP");
    assert_eq!(resposta.status(), axum::http::StatusCode::OK);
    let corpo: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resposta.into_body(), 65536)
            .await
            .expect("corpo"),
    )
    .expect("JSON");
    let trace_http = corpo["trace_id"].as_str().expect("trace HTTP").to_owned();
    let linhas = registro.consultar(pedido).await.expect("consulta durável");
    assert_eq!(linhas[0]["estado"], "concluida");
    assert_eq!(linhas[0]["resultado"], "ok");
    assert_eq!(linhas[0]["trace_id"], trace_http);
    println!("trace_id_http_duravel={trace_http}");

    // Cenário 3: erro real e barato. A busca aponta para um endereço que não existe. A tarefa
    // falha e o trace registra o erro, para a consulta por status=error ter o que encontrar.
    let sem_busca = Estado {
        registro: None,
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
    let mut linhas = 0;
    for _ in 0..15 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        linhas = linhas_no_loki_com_texto(&trace_controle)
            .await
            .expect("consulta Loki");
        if linhas > 0 {
            break;
        }
    }
    assert!(
        linhas > 0,
        "log correlacionado deve chegar ao Loki sem shutdown"
    );

    // Falhas de exportação contadas pelo detector, antes e depois do shutdown.
    for (indice, sinal) in telemetry::falhas::SINAIS.iter().enumerate() {
        println!(
            "falhas_antes_{sinal}={}",
            telemetry::falhas::contagem(indice)
        );
    }
    // O lote de exportação é descarregado antes de sair.
    telemetria.shutdown();
    // Confere o caminho OTLP -> Tempo, além do log recebido pelo Loki.
    for id in [
        &trace_a,
        &trace_b,
        &trace_c,
        &trace_d,
        &trace_marcada,
        &trace_http,
    ] {
        let mut encontrado = None;
        for _ in 0..45 {
            let resposta = reqwest::get(format!("http://lgtm:3200/api/traces/{id}"))
                .await
                .expect("Tempo");
            if resposta.status().is_success() {
                let trace: serde_json::Value = resposta.json().await.expect("trace JSON");
                // Tempo pode devolver um trace parcial: os dois serviços exportam
                // em lotes independentes. Esperar a árvore inteira, não o primeiro lote.
                let texto = trace.to_string();
                // O filtro com marcador não encontra candidatos, logo não gera checks.
                if ["agent.task", "llm.call", "busca.requisicao"]
                    .iter()
                    .all(|nome| texto.contains(nome))
                    && (id == &trace_marcada || texto.contains("openfga.check"))
                {
                    encontrado = Some(trace);
                    break;
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        let trace = encontrado
            .unwrap_or_else(|| panic!("trace {id} deve chegar completo ao Tempo em até 90 s"));
        let texto = trace.to_string();
        for nome in ["agent.task", "llm.call", "busca.requisicao"] {
            assert!(
                texto.contains(nome),
                "etapa {nome} ausente no trace distribuído"
            );
        }
        if id != &trace_marcada {
            assert!(
                texto.contains("openfga.check"),
                "candidatos exigem checks reais"
            );
        }
        assert!(
            !texto.contains("MARCA-"),
            "marcador privado exportado ao Tempo"
        );
        if id == &trace_http {
            assert!(texto.contains("registro.aceitar"));
            assert!(texto.contains("registro.concluir"));
        }
    }
    // Confere nomes e atributos após a tradução OTLP -> Prometheus.
    for expressao in [
        "sum(atlas_tarefa_aceitas_total{job=\"agent\"})",
        "sum(atlas_tarefa_finalizadas_total{job=\"agent\",task_status=\"ok\"})",
        "sum(atlas_tarefa_aceita_ate_final_seconds_count{job=\"agent\",task_status=\"ok\"})",
        "sum(atlas_llm_uso_cobertura_total{job=\"agent\",uso_campo=\"custo\",uso_disponibilidade=\"disponivel\"})",
    ] {
        let mut url = reqwest::Url::parse("http://lgtm:9090/api/v1/query").expect("URL fixa");
        url.query_pairs_mut().append_pair("query", expressao);
        let mut observado = false;
        for _ in 0..20 {
            let dados: serde_json::Value = reqwest::get(url.clone())
                .await
                .expect("Prometheus")
                .error_for_status()
                .expect("consulta válida")
                .json()
                .await
                .expect("métricas JSON");
            if dados["data"]["result"][0]["value"][1]
                .as_str()
                .and_then(|v| v.parse::<f64>().ok())
                .is_some_and(|n| n >= 1.0)
            {
                observado = true;
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        assert!(observado, "série deve chegar via OTLP: {expressao}");
    }
    sqlx::query("DELETE FROM agent_task_runs WHERE request_id=$1")
        .bind(pedido)
        .execute(&pool)
        .await
        .expect("limpar somente fixture HTTP própria");
    for (indice, sinal) in telemetry::falhas::SINAIS.iter().enumerate() {
        println!(
            "falhas_depois_{sinal}={}",
            telemetry::falhas::contagem(indice)
        );
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
}
