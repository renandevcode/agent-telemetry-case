// Consultas do CRM. Todo SQL é fixo, em texto; valores vêm sempre por parâmetro ($n).
// Nunca montamos SQL a partir de texto do usuário.
//
// Cada função abre um span próprio (`db.acquire` ou `db.query`) e registra a duração na
// métrica de banco. Os spans levam só o nome da operação, nunca o SQL nem os parâmetros.

use std::time::{Duration, Instant};

use serde::Serialize;
use sqlx::pool::PoolConnection;
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgConnection, PgPool, Postgres};
use tracing::Instrument;
use uuid::Uuid;

use crate::metricas;

#[derive(Debug, Clone, Serialize, PartialEq, Eq, sqlx::FromRow)]
pub struct Registro {
    pub id: Uuid,
    pub titulo: String,
    pub empresa: String,
    pub descricao: String,
    pub status: String,
    pub visibilidade: String,
    pub valor: String,
    pub fechamento: Option<String>,
}

pub async fn connect_with_retry(
    url: &str,
    attempts: u32,
    delay: Duration,
) -> Result<PgPool, sqlx::Error> {
    let mut attempt = 1;
    loop {
        match PgPoolOptions::new().max_connections(10).connect(url).await {
            Ok(pool) => return Ok(pool),
            Err(err) if attempt >= attempts => return Err(err),
            Err(_) => {
                attempt += 1;
                tokio::time::sleep(delay).await;
            }
        }
    }
}

/// Pega uma conexão do pool. A espera aqui é contenção: o span mostra quanto a busca esperou.
pub async fn conexao(pool: &PgPool) -> Result<PoolConnection<Postgres>, sqlx::Error> {
    let span = tracing::info_span!(
        "db.acquire",
        "db.operacao" = "acquire",
        "otel.status_code" = tracing::field::Empty
    );
    let inicio = Instant::now();
    let resultado = pool.acquire().instrument(span.clone()).await;
    if resultado.is_err() {
        span.record("otel.status_code", "ERROR");
    }
    metricas::duracao_banco("acquire", inicio.elapsed());
    resultado
}

pub async fn usuario_existe(
    conexao: &mut PgConnection,
    usuario: Uuid,
) -> Result<bool, sqlx::Error> {
    let span = tracing::info_span!(
        "db.query",
        "db.operacao" = "usuario_existe",
        "otel.status_code" = tracing::field::Empty
    );
    let inicio = Instant::now();
    let resultado = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
        .bind(usuario)
        .fetch_one(conexao)
        .instrument(span.clone())
        .await;
    if resultado.is_err() {
        span.record("otel.status_code", "ERROR");
    }
    metricas::duracao_banco("usuario_existe", inicio.elapsed());
    resultado
}

// Filtros já validados. None = filtro ausente: o SQL aceita NULL e ignora o filtro.
pub struct FiltrosSql<'a> {
    pub status: Option<&'a str>,
    pub padrao_texto: Option<&'a str>,
    pub valor_min: Option<&'a str>,
    pub valor_max: Option<&'a str>,
    pub fechamento_de: Option<&'a str>,
    pub fechamento_ate: Option<&'a str>,
}

// Uma página de candidatos a partir de `deslocamento`, na ordem estável por `id`.
// Os candidatos ainda não passaram pela autorização; quem decide é o OpenFGA.
pub async fn candidatos(
    conexao: &mut PgConnection,
    f: &FiltrosSql<'_>,
    deslocamento: i64,
    tamanho: i64,
) -> Result<Vec<Registro>, sqlx::Error> {
    let span = tracing::info_span!(
        "db.query",
        "db.operacao" = "candidatos",
        "db.linhas" = tracing::field::Empty,
        "otel.status_code" = tracing::field::Empty
    );
    let inicio = Instant::now();
    let resultado = sqlx::query_as::<_, Registro>(
        "SELECT id, title AS titulo, company_name AS empresa, description AS descricao,
                status, visibility AS visibilidade, amount::text AS valor,
                expected_close_date::text AS fechamento
         FROM crm_records
         WHERE ($1::text IS NULL OR status = $1)
           AND ($2::text IS NULL OR title ILIKE $2 OR company_name ILIKE $2 OR description ILIKE $2)
           AND ($3::text IS NULL OR amount >= $3::text::numeric)
           AND ($4::text IS NULL OR amount <= $4::text::numeric)
           AND ($5::text IS NULL OR expected_close_date >= $5::text::date)
           AND ($6::text IS NULL OR expected_close_date <= $6::text::date)
         ORDER BY id
         OFFSET $7 LIMIT $8",
    )
    .bind(f.status)
    .bind(f.padrao_texto)
    .bind(f.valor_min)
    .bind(f.valor_max)
    .bind(f.fechamento_de)
    .bind(f.fechamento_ate)
    .bind(deslocamento)
    .bind(tamanho)
    .fetch_all(conexao)
    .instrument(span.clone())
    .await;
    match &resultado {
        Ok(linhas) => span.record("db.linhas", linhas.len() as u64),
        Err(_) => span.record("otel.status_code", "ERROR"),
    };
    metricas::duracao_banco("candidatos", inicio.elapsed());
    resultado
}
