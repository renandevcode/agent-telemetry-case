// Consultas do CRM. Todo SQL é fixo, em texto; valores vêm sempre por parâmetro ($n).
// Nunca montamos SQL a partir de texto do usuário.

use std::time::Duration;

use serde::Serialize;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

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

pub async fn usuario_existe(pool: &PgPool, usuario: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
        .bind(usuario)
        .fetch_one(pool)
        .await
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
    pool: &PgPool,
    f: &FiltrosSql<'_>,
    deslocamento: i64,
    tamanho: i64,
) -> Result<Vec<Registro>, sqlx::Error> {
    sqlx::query_as::<_, Registro>(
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
    .fetch_all(pool)
    .await
}
