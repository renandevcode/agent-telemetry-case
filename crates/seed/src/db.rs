// Acesso ao PostgreSQL do CRM: conexão, migração e carga em uma transação.

use std::collections::BTreeSet;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

use crate::dataset::Dataset;

// Data de referência do dataset. Os registros guardam deslocamentos em dias a partir dela.
pub const REFERENCE_DATE: &str = "2026-01-01";
pub const REFERENCE_TIMESTAMP: &str = "2026-01-01T00:00:00Z";

// Tenta conectar algumas vezes: o PostgreSQL pode estar subindo quando o seed começa.
// O limite é fixo e curto, para que uma falha real apareça em tempo razoável.
pub async fn connect_with_retry(
    url: &str,
    attempts: u32,
    delay: Duration,
) -> Result<PgPool, sqlx::Error> {
    let mut attempt = 1;
    loop {
        match PgPoolOptions::new().max_connections(5).connect(url).await {
            Ok(pool) => return Ok(pool),
            // Na última tentativa, devolve o erro real em vez de esperar de novo.
            Err(err) if attempt >= attempts => return Err(err),
            Err(_) => {
                attempt += 1;
                tokio::time::sleep(delay).await;
            }
        }
    }
}

pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    // O macro lê os arquivos da pasta migrations em tempo de compilação e os embute no binário.
    sqlx::migrate!("./migrations").run(pool).await
}

// Carga em uma única transação: ou entra tudo, ou nada. ON CONFLICT DO NOTHING torna a
// carga repetível, já que os IDs são determinísticos.
pub async fn load(pool: &PgPool, dataset: &Dataset) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;

    for team in &dataset.teams {
        sqlx::query(
            "INSERT INTO teams (id, name, created_at) VALUES ($1, $2, $3::text::timestamptz)
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(team.id)
        .bind(&team.name)
        .bind(REFERENCE_TIMESTAMP)
        .execute(&mut *tx)
        .await?;
    }

    for user in &dataset.users {
        sqlx::query(
            "INSERT INTO users (id, team_id, name, email, created_at)
             VALUES ($1, $2, $3, $4, $5::text::timestamptz)
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(user.id)
        .bind(user.team_id)
        .bind(&user.name)
        .bind(&user.email)
        .bind(REFERENCE_TIMESTAMP)
        .execute(&mut *tx)
        .await?;
    }

    for record in &dataset.records {
        // amount: o valor chega em centavos (inteiro) e é convertido para NUMERIC(14,2),
        // sem passar por ponto flutuante. Data: deslocamento em dias a partir da referência.
        sqlx::query(
            "INSERT INTO crm_records (
                 id, team_id, title, company_name, description, status, visibility,
                 amount, expected_close_date, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7,
                 $8::bigint::numeric / 100,
                 CASE WHEN $9::int IS NULL THEN NULL
                      ELSE $10::text::date + $9::int END,
                 $11::text::timestamptz, $11::text::timestamptz)
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(record.id)
        .bind(record.team_id)
        .bind(&record.title)
        .bind(&record.company_name)
        .bind(&record.description)
        .bind(record.status)
        .bind(record.visibility)
        .bind(record.amount_cents)
        .bind(record.close_offset_days)
        .bind(REFERENCE_DATE)
        .bind(REFERENCE_TIMESTAMP)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await
}

pub struct Counts {
    pub teams: i64,
    pub users: i64,
    pub records: i64,
    pub public_records: i64,
}

pub async fn counts(pool: &PgPool) -> Result<Counts, sqlx::Error> {
    let teams: i64 = sqlx::query_scalar("SELECT count(*) FROM teams")
        .fetch_one(pool)
        .await?;
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(pool)
        .await?;
    let records: i64 = sqlx::query_scalar("SELECT count(*) FROM crm_records")
        .fetch_one(pool)
        .await?;
    let public_records: i64 =
        sqlx::query_scalar("SELECT count(*) FROM crm_records WHERE visibility = 'public'")
            .fetch_one(pool)
            .await?;
    Ok(Counts {
        teams,
        users,
        records,
        public_records,
    })
}

// Verdadeiro se o usuário existe no CRM. A busca (E3) usa isto para rejeitar usuário
// inexistente antes de qualquer consulta de autorização.
pub async fn user_exists(pool: &PgPool, user_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
        .bind(user_id)
        .fetch_one(pool)
        .await
}

// Lista de usuários do CRM, com o time de cada um. Usada pela verificação.
pub async fn all_users(pool: &PgPool) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    sqlx::query_as("SELECT id, team_id FROM users ORDER BY id")
        .fetch_all(pool)
        .await
}

// Conjunto de acesso calculado pelo próprio CRM, a partir dos dados gravados (não do gerador).
// É a referência que o OpenFGA precisa reproduzir.
pub async fn access_from_crm(pool: &PgPool, user_id: Uuid) -> Result<BTreeSet<Uuid>, sqlx::Error> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT r.id FROM crm_records r
         JOIN users u ON u.id = $1
         WHERE r.visibility = 'public' OR r.team_id = u.team_id",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(ids.into_iter().collect())
}
