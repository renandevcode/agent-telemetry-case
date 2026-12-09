//! Auditoria durável das tarefas HTTP. O PostgreSQL é a fonte de verdade depois
//! de uma queda; contadores em memória sozinhos não recuperam tarefas perdidas.
//! Os métodos têm prazo curto e os chamadores registram só categorias de erro.

use std::time::Duration;

use serde_json::Value;
use sqlx::{PgPool, postgres::PgPoolOptions};
use uuid::Uuid;

#[derive(Clone)]
pub struct Registro {
    pool: PgPool,
    instancia: Uuid,
}

impl Registro {
    #[cfg(test)]
    pub(crate) fn de_pool_para_teste(pool: PgPool) -> Self {
        Self {
            pool,
            instancia: Uuid::new_v4(),
        }
    }
    pub async fn conectar(url: &str) -> Result<Self, sqlx::Error> {
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(2))
            .connect(url)
            .await?;
        let registro = Self {
            pool,
            instancia: Uuid::new_v4(),
        };
        if !registro.pronto().await {
            return Err(sqlx::Error::RowNotFound);
        }
        Ok(registro)
    }

    pub async fn pronto(&self) -> bool {
        tokio::time::timeout(Duration::from_secs(2), async {
            sqlx::query("SELECT id FROM agent_task_runs LIMIT 0")
                .execute(&self.pool)
                .await
                .is_ok()
        })
        .await
        .unwrap_or(false)
    }

    pub async fn aceitar(
        &self,
        id: Uuid,
        pedido: Uuid,
        trace: &str,
        limite: Duration,
    ) -> Result<(), sqlx::Error> {
        // Cinco segundos de margem para persistir a conclusão após o deadline do
        // executor. O reconciliador não presume que outra instância caiu.
        let segundos = limite.as_secs_f64() + 5.0;
        let trace = (trace.len() == 32
            && trace.bytes().all(|b| b.is_ascii_hexdigit())
            && trace.bytes().any(|b| b != b'0'))
        .then(|| trace.to_ascii_lowercase());
        tokio::time::timeout(Duration::from_secs(3), async {
            sqlx::query("INSERT INTO agent_task_runs (id, request_id, instance_id, trace_id, prazo_em)
                VALUES ($1, $2, $3, $4, clock_timestamp() + $5::double precision * interval '1 second')")
                .bind(id).bind(pedido).bind(self.instancia).bind(trace).bind(segundos)
                .execute(&self.pool).await?;
            Ok(())
        }).await.map_err(|_| sqlx::Error::PoolTimedOut)?
    }

    pub async fn concluir(
        &self,
        id: Uuid,
        resultado: &str,
        uso: Value,
    ) -> Result<f64, sqlx::Error> {
        tokio::time::timeout(Duration::from_secs(3), async {
            // Só a transição em_andamento -> concluida é permitida. Um resultado
            // já reconciliado como desconhecido não é reescrito silenciosamente.
            sqlx::query_scalar::<_, f64>(
                "UPDATE agent_task_runs
                SET estado = 'concluida', resultado = $2, uso = $3::text::jsonb,
                    finalizada_em = clock_timestamp()
                WHERE id = $1 AND estado = 'em_andamento'
                RETURNING EXTRACT(EPOCH FROM (finalizada_em - aceita_em))::double precision",
            )
            .bind(id)
            .bind(resultado)
            .bind(uso.to_string())
            .fetch_one(&self.pool)
            .await
        })
        .await
        .map_err(|_| sqlx::Error::PoolTimedOut)?
    }

    pub async fn reconciliar(&self) -> Result<u64, sqlx::Error> {
        tokio::time::timeout(Duration::from_secs(3), async {
            let resultado = sqlx::query(
                "UPDATE agent_task_runs
                SET estado = 'resultado_desconhecido', finalizada_em = clock_timestamp()
                WHERE estado = 'em_andamento' AND prazo_em < clock_timestamp()",
            )
            .execute(&self.pool)
            .await?;
            Ok(resultado.rows_affected())
        })
        .await
        .map_err(|_| sqlx::Error::PoolTimedOut)?
    }

    /// Coorte por aceitação dos últimos 28 dias, consolidada só após o prazo.
    /// Entrada sintaticamente inválida não chega à tabela. Usuário posteriormente
    /// rejeitado fica explicitamente fora; provedor, timeout e desconhecido ficam.
    pub async fn resumo(&self) -> Result<Value, sqlx::Error> {
        let texto = tokio::time::timeout(Duration::from_secs(3), async {
            sqlx::query_scalar::<_, String>("WITH coorte AS (
                SELECT *, prazo_em <= CURRENT_TIMESTAMP AS madura
                FROM agent_task_runs
                WHERE aceita_em >= CURRENT_TIMESTAMP - interval '28 days'
            ), contagem AS (
                SELECT COUNT(*) FILTER (WHERE madura AND resultado IS DISTINCT FROM 'usuario_invalido') AS aceitas,
                    COUNT(*) FILTER (WHERE madura AND estado = 'concluida' AND resultado = 'ok') AS sucessos,
                    COUNT(*) FILTER (WHERE madura AND estado = 'concluida' AND resultado = 'ok'
                        AND finalizada_em - aceita_em <= interval '6 seconds') AS no_prazo,
                    COUNT(*) FILTER (WHERE madura AND estado = 'concluida'
                        AND resultado NOT IN ('ok','usuario_invalido')) AS falhas,
                    COUNT(*) FILTER (WHERE madura AND estado != 'concluida') AS desconhecidas,
                    COUNT(*) FILTER (WHERE NOT madura) AS aguardando_prazo,
                    COUNT(*) FILTER (WHERE madura AND resultado = 'usuario_invalido') AS excluidas
                FROM coorte
            ) SELECT jsonb_build_object('janela_dias', 28,
                'aceitas_consolidadas', aceitas, 'sucessos', sucessos,
                'sucessos_ate_6s', no_prazo, 'falhas_confirmadas', falhas,
                'resultados_desconhecidos', desconhecidas,
                'aguardando_prazo', aguardando_prazo, 'usuarios_invalidos_excluidos', excluidas,
                'fracao_sucesso', sucessos::double precision / NULLIF(aceitas,0),
                'fracao_sucesso_ate_6s', no_prazo::double precision / NULLIF(aceitas,0))::text FROM contagem")
                .fetch_one(&self.pool).await
        }).await.map_err(|_| sqlx::Error::PoolTimedOut)??;
        serde_json::from_str(&texto).map_err(|e| sqlx::Error::Decode(Box::new(e)))
    }

    /// Retorna todas as execuções daquele request_id; ele não faz deduplicação.
    pub async fn consultar(&self, pedido: Uuid) -> Result<Value, sqlx::Error> {
        let texto = tokio::time::timeout(Duration::from_secs(3), async {
            sqlx::query_scalar::<_, String>(
                "SELECT COALESCE(jsonb_agg(jsonb_build_object(
                'task_id', id, 'request_id', request_id, 'trace_id', trace_id,
                'estado', estado, 'resultado', resultado, 'aceita_em', aceita_em,
                'prazo_em', prazo_em, 'finalizada_em', finalizada_em, 'uso', uso)
                ORDER BY aceita_em), '[]'::jsonb)::text FROM agent_task_runs WHERE request_id=$1",
            )
            .bind(pedido)
            .fetch_one(&self.pool)
            .await
        })
        .await
        .map_err(|_| sqlx::Error::PoolTimedOut)??;
        serde_json::from_str(&texto).map_err(|e| sqlx::Error::Decode(Box::new(e)))
    }

    async fn remover_antigos(&self) -> Result<(), sqlx::Error> {
        // 35 dias cobre a coorte de 28 dias com margem. Só a tabela operacional
        // desta funcionalidade é afetada; nenhum dado do CRM ou OpenFGA é apagado.
        tokio::time::timeout(Duration::from_secs(3), async {
            sqlx::query(
                "DELETE FROM agent_task_runs WHERE estado != 'em_andamento'
                AND aceita_em < CURRENT_TIMESTAMP - interval '35 days'",
            )
            .execute(&self.pool)
            .await?;
            Ok(())
        })
        .await
        .map_err(|_| sqlx::Error::PoolTimedOut)?
    }
}

pub async fn manter(registro: Registro) {
    let mut intervalo = tokio::time::interval(Duration::from_secs(5));
    intervalo.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut voltas = 0u16;
    loop {
        intervalo.tick().await;
        match registro.reconciliar().await {
            Ok(n) => crate::metricas::desconhecidas(n),
            Err(_) => registrar_falha("registro_reconciliacao"),
        }
        if voltas == 0 && registro.remover_antigos().await.is_err() {
            registrar_falha("registro_retencao");
        }
        voltas = (voltas + 1) % 720;
    }
}

fn registrar_falha(categoria: &'static str) {
    // Contexto do evento de diagnóstico; não pretende medir a operação já encerrada.
    let span = tracing::error_span!(
        "ops.registro",
        "ops.category" = "infra",
        "otel.status_code" = "ERROR"
    );
    span.in_scope(|| {
        tracing::warn!(
            erro.categoria = categoria,
            "registro de tarefa indisponível"
        )
    });
}

#[cfg(test)]
mod testes {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    async fn ambiente() -> Registro {
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
        let pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .expect("PostgreSQL de teste");
        sqlx::raw_sql(include_str!(
            "../../seed/migrations/0002_agent_task_runs.sql"
        ))
        .execute(&pool)
        .await
        .expect("esquema operacional");
        Registro::de_pool_para_teste(pool)
    }

    async fn limpar(registro: &Registro) {
        sqlx::query("DELETE FROM agent_task_runs WHERE instance_id=$1")
            .bind(registro.instancia)
            .execute(&registro.pool)
            .await
            .expect("limpar apenas fixtures próprias");
    }

    #[tokio::test]
    #[ignore = "integração sem modelo pago: requer PostgreSQL do Compose"]
    async fn registro_preserva_coorte_e_reconcilia_pendencias_apos_reinicio() {
        let registro = ambiente().await;
        let pedido = Uuid::new_v4();
        let mut ids = Vec::new();
        for resultado in [
            Some("ok"),
            Some("falha_dependencia"),
            Some("usuario_invalido"),
            None,
        ] {
            let id = Uuid::new_v4();
            ids.push(id);
            registro
                .aceitar(
                    id,
                    pedido,
                    "0123456789abcdef0123456789abcdef",
                    Duration::from_secs(120),
                )
                .await
                .expect("aceitar");
            if let Some(resultado) = resultado {
                registro
                    .concluir(
                        id,
                        resultado,
                        crate::openrouter::Totais::zerado().para_json(),
                    )
                    .await
                    .expect("concluir");
            }
        }
        // Coorte antiga e já consolidável, sem esperar o relógio nos testes.
        sqlx::query("UPDATE agent_task_runs SET aceita_em=CURRENT_TIMESTAMP-interval '10 minutes',
            prazo_em=CURRENT_TIMESTAMP-interval '9 minutes',
            finalizada_em=CASE WHEN estado='concluida' THEN CURRENT_TIMESTAMP-interval '10 minutes'+interval '1 second' ELSE NULL END
            WHERE instance_id=$1")
            .bind(registro.instancia).execute(&registro.pool).await.expect("envelhecer fixtures");
        let recente = Uuid::new_v4();
        registro
            .aceitar(recente, pedido, "indisponível", Duration::from_secs(120))
            .await
            .expect("aceitar recente");
        // Outra instância vê o estado persistido. Não transforma tarefa ainda no
        // prazo em falha só porque a identidade da instância mudou.
        let reinicio = Registro::de_pool_para_teste(registro.pool.clone());
        reinicio.reconciliar().await.expect("reconciliar");
        let linhas = reinicio.consultar(pedido).await.expect("consultar");
        let linhas = linhas.as_array().expect("lista");
        assert_eq!(linhas.len(), 5, "request_id não deduplica execuções");
        let perdida = linhas
            .iter()
            .find(|l| l["task_id"] == ids[3].to_string())
            .expect("perdida");
        assert_eq!(perdida["estado"], "resultado_desconhecido");
        assert!(perdida["resultado"].is_null());
        assert!(perdida["uso"].is_null());
        let anterior = perdida.clone();
        let ativa = linhas
            .iter()
            .find(|l| l["task_id"] == recente.to_string())
            .expect("ativa");
        assert_eq!(ativa["estado"], "em_andamento");
        assert!(ativa["trace_id"].is_null());
        assert!(
            reinicio
                .concluir(
                    ids[3],
                    "ok",
                    crate::openrouter::Totais::zerado().para_json()
                )
                .await
                .is_err(),
            "não reescrever um resultado desconhecido"
        );
        reinicio.reconciliar().await.expect("segunda passagem");
        let depois = reinicio.consultar(pedido).await.expect("consultar");
        assert_eq!(
            depois
                .as_array()
                .expect("lista")
                .iter()
                .find(|l| l["task_id"] == ids[3].to_string()),
            Some(&anterior)
        );
        let resumo = reinicio.resumo().await.expect("coorte");
        let n = |campo: &str| resumo[campo].as_u64().expect("contagem");
        assert_eq!(
            n("aceitas_consolidadas"),
            n("sucessos") + n("falhas_confirmadas") + n("resultados_desconhecidos")
        );
        assert!(n("aceitas_consolidadas") >= 3);
        assert!(n("usuarios_invalidos_excluidos") >= 1);
        assert!(n("aguardando_prazo") >= 1);
        assert!(
            resumo["fracao_sucesso_ate_6s"].as_f64().expect("fração")
                <= resumo["fracao_sucesso"].as_f64().expect("fração")
        );
        limpar(&registro).await;
    }

    #[tokio::test]
    #[ignore = "integração sem modelo pago: requer PostgreSQL do Compose"]
    async fn cancelamento_do_handler_fica_desconhecido_apos_o_prazo() {
        let _trava = crate::testes::trava().await;
        let (_captura, _guarda) = telemetry::captura::Captura::iniciar();
        let registro = ambiente().await;
        let busca = crate::testes::busca_no_falso().await;
        let mut estado = crate::testes::estado_com(&busca, |_| {}).await;
        estado.registro = Some(registro.clone());
        let pedido = Uuid::new_v4();
        let tarefa = tokio::spawn(
            crate::http::rotas(estado).oneshot(
                Request::post("/tasks")
                    .header("content-type", "application/json")
                    .header("x-request-id", pedido.to_string())
                    .body(Body::from(
                        serde_json::json!({
                            "user_id": crate::testes::usuario(), "question": "LENTO"
                        })
                        .to_string(),
                    ))
                    .expect("pedido"),
            ),
        );
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if registro
                    .consultar(pedido)
                    .await
                    .expect("consulta")
                    .as_array()
                    .expect("lista")
                    .len()
                    == 1
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("aceitação antes de interromper");
        tarefa.abort();
        assert!(
            tarefa
                .await
                .expect_err("handler interrompido")
                .is_cancelled()
        );
        assert_eq!(
            registro.consultar(pedido).await.expect("consulta")[0]["estado"],
            "em_andamento"
        );
        sqlx::query("UPDATE agent_task_runs SET aceita_em=CURRENT_TIMESTAMP-interval '10 minutes', prazo_em=CURRENT_TIMESTAMP-interval '9 minutes' WHERE instance_id=$1")
            .bind(registro.instancia).execute(&registro.pool).await.expect("avançar fixture");
        let reinicio = Registro::de_pool_para_teste(registro.pool.clone());
        reinicio
            .reconciliar()
            .await
            .expect("reconciliar após reinício");
        let linhas = reinicio.consultar(pedido).await.expect("consulta");
        assert_eq!(linhas[0]["estado"], "resultado_desconhecido");
        assert!(linhas[0]["resultado"].is_null());
        assert!(
            linhas[0]["uso"].is_null(),
            "interrupção não demonstra consumo zero"
        );
        limpar(&registro).await;
    }

    #[tokio::test]
    #[ignore = "integração sem modelo pago: requer PostgreSQL do Compose"]
    async fn http_registra_resultado_sem_pergunta_resposta_ou_usuario() {
        let _trava = crate::testes::trava().await;
        let (_captura, _guarda) = telemetry::captura::Captura::iniciar();
        let registro = ambiente().await;
        let busca = crate::testes::busca_no_falso().await;
        let mut estado = crate::testes::estado_com(&busca, |_| {}).await;
        estado.registro = Some(registro.clone());
        for pergunta in ["MARCADOR", "ERRO400"] {
            let pedido = Uuid::new_v4();
            let resposta = crate::http::rotas(estado.clone()).oneshot(Request::post("/tasks")
                .header("content-type", "application/json").header("x-request-id", pedido.to_string())
                .body(Body::from(serde_json::json!({"user_id":crate::testes::usuario(),"question":pergunta}).to_string())).expect("pedido"))
                .await.expect("resposta");
            assert_eq!(
                resposta.status().as_u16(),
                if pergunta == "MARCADOR" { 200 } else { 503 }
            );
            let linhas = registro.consultar(pedido).await.expect("registro");
            assert_eq!(linhas[0]["estado"], "concluida");
            assert_eq!(
                linhas[0]["resultado"],
                if pergunta == "MARCADOR" {
                    "ok"
                } else {
                    "falha_dependencia"
                }
            );
            if pergunta == "ERRO400" {
                assert_eq!(linhas[0]["uso"]["custo"], "indisponível");
            }
            let texto = linhas.to_string();
            for proibido in [
                "MARCA-",
                "MARCADOR",
                "ERRO400",
                &crate::testes::usuario().to_string(),
                "question",
                "resposta",
            ] {
                assert!(
                    !texto.contains(proibido),
                    "registro durável não pode guardar conteúdo"
                );
            }
        }
        limpar(&registro).await;
    }
}
