// seed: carrega o CRM sintético no PostgreSQL e as relações no OpenFGA, e verifica a
// consistência entre os dois.
//
//   seed load    carrega (padrão). Repetível: IDs determinísticos e ON CONFLICT / on_duplicate.
//   seed verify  confere contagens e compara, para cada usuário, o conjunto visível pelo
//                CRM com o conjunto que o OpenFGA devolve. Sai com erro se houver divergência.
//
// Variáveis: DATABASE_URL (banco do CRM) e OPENFGA_URL (API HTTP do OpenFGA, sem segredo).

mod dataset;
mod db;

#[cfg(test)]
mod integracao;

use std::env;
use std::error::Error;
use std::time::Duration;

use serde_json::Value;
use tracing::{info, info_span};
use uuid::Uuid;

use common::openfga::Client;

// Nome da store no OpenFGA. A busca encontra a store pelo ID impresso na carga.
const STORE_NAME: &str = "case-atlas";

// Modelo de autorização, embutido no binário a partir de authz/model.json.
const MODEL_JSON: &str = include_str!("../authz/model.json");

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let telemetry = telemetry::init("seed")?;
    let result = run().await;
    if result.is_err() {
        tracing::error!(erro.categoria = "seed", "seed terminou com erro");
    }
    telemetry.shutdown();
    result
}

async fn run() -> Result<(), Box<dyn Error>> {
    let mode = env::args().nth(1).unwrap_or_else(|| "load".to_string());
    let _span = info_span!("ops.seed", "ops.category" = "infra", modo = %mode).entered();

    let database_url = env::var("DATABASE_URL").map_err(|_| "DATABASE_URL não definido")?;
    let openfga_url = env::var("OPENFGA_URL").map_err(|_| "OPENFGA_URL não definido")?;

    // Espera o banco: até 60 tentativas de 2 s (cerca de 2 min).
    let pool = db::connect_with_retry(&database_url, 60, Duration::from_secs(2)).await?;
    db::migrate(&pool).await?;

    match mode.as_str() {
        "load" => load(&pool, &openfga_url).await,
        "verify" => verify(&pool, &openfga_url).await,
        outro => Err(format!("modo desconhecido: {outro} (use load ou verify)").into()),
    }
}

async fn load(pool: &sqlx::PgPool, openfga_url: &str) -> Result<(), Box<dyn Error>> {
    let ds = dataset::generate();
    db::load(pool, &ds).await?;
    let counts = db::counts(pool).await?;
    info!(
        times = counts.teams,
        usuarios = counts.users,
        registros = counts.records,
        publicos = counts.public_records,
        "carga do CRM concluída"
    );

    let fga = Client::new(openfga_url)?;
    fga.wait_ready(60, Duration::from_secs(2)).await?;

    // Store: reaproveita a existente pelo nome, senão cria. Modelo: cria só se a store não tem.
    let store_id = match fga.find_store(STORE_NAME).await? {
        Some(id) => id,
        None => fga.create_store(STORE_NAME).await?,
    };
    let model_id = match fga.latest_model(&store_id).await? {
        Some(id) => id,
        None => {
            let model: Value = serde_json::from_str(MODEL_JSON)?;
            fga.create_model(&store_id, &model).await?
        }
    };

    let tuples = dataset::tuples(&ds);
    fga.write_tuples(&store_id, &model_id, &tuples).await?;
    info!(tuplas = tuples.len(), "relações gravadas no OpenFGA");

    // IDs não são segredos. Eles vão para o .env de quem roda a busca (E3).
    println!("OPENFGA_STORE_ID={store_id}");
    println!("OPENFGA_MODEL_ID={model_id}");
    Ok(())
}

async fn verify(pool: &sqlx::PgPool, openfga_url: &str) -> Result<(), Box<dyn Error>> {
    let counts = db::counts(pool).await?;
    let esperado = (
        dataset::TEAM_COUNT as i64,
        (dataset::TEAM_COUNT * dataset::USERS_PER_TEAM) as i64,
        (dataset::TEAM_COUNT * (dataset::PRIVATE_PER_TEAM + dataset::PUBLIC_PER_TEAM)) as i64,
        (dataset::TEAM_COUNT * dataset::PUBLIC_PER_TEAM) as i64,
    );
    let obtido = (
        counts.teams,
        counts.users,
        counts.records,
        counts.public_records,
    );
    if obtido != esperado {
        return Err(format!("contagens fora do esperado: {obtido:?} != {esperado:?}").into());
    }

    let fga = Client::new(openfga_url)?;
    fga.wait_ready(60, Duration::from_secs(2)).await?;
    // Verifica o mesmo par usado pela busca, mesmo quando não é o modelo mais
    // recente. Um par parcial nunca pode cair silenciosamente na descoberta.
    let ids = ids_configurados(
        &env::var("OPENFGA_STORE_ID").unwrap_or_default(),
        &env::var("OPENFGA_MODEL_ID").unwrap_or_default(),
    )?;
    let (store_id, model_id) = match ids {
        Some(ids) => ids,
        None => {
            let store = fga
                .find_store(STORE_NAME)
                .await?
                .ok_or("store do OpenFGA não existe; rode seed load antes")?;
            let modelo = fga
                .latest_model(&store)
                .await?
                .ok_or("store sem modelo de autorização")?;
            (store, modelo)
        }
    };
    if !fga.modelo_disponivel(&store_id, &model_id).await {
        return Err("store/modelo configurados indisponíveis no OpenFGA".into());
    }

    // Primeiro: o CRM gravado deve bater com a regra do plano (referência do gerador).
    let ds = dataset::generate();
    let mut divergencias_crm = 0;
    for user in &ds.users {
        if db::access_from_crm(pool, user.id).await? != dataset::expected_access(&ds, user) {
            divergencias_crm += 1;
        }
    }

    // Para cada usuário: o que o CRM diz que ele vê deve ser igual ao que o OpenFGA devolve.
    let users = db::all_users(pool).await?;
    let mut divergencias = 0;
    for (user_id, _team_id) in &users {
        let do_crm = db::access_from_crm(pool, *user_id).await?;
        let do_openfga = fga.viewable_records(&store_id, &model_id, *user_id).await?;
        if do_crm != do_openfga {
            divergencias += 1;
            // Sem o UUID do usuário: o log vai para o Loki. Sai só o número da divergência.
            tracing::error!(
                divergencia = divergencias,
                crm = do_crm.len(),
                openfga = do_openfga.len(),
                "conjunto de acesso divergente"
            );
        }
    }

    // Usuário inexistente deve ser rejeitado pelo CRM (a busca da E3 faz o mesmo).
    let fantasma = Uuid::nil();
    let existe = db::user_exists(pool, fantasma).await?;
    if existe {
        return Err("UUID inexistente foi aceito como usuário".into());
    }

    println!("usuarios_verificados={}", users.len());
    println!("divergencias_crm_vs_regra={divergencias_crm}");
    println!("divergencias_openfga_vs_crm={divergencias}");
    println!("usuario_inexistente_rejeitado=sim");
    if divergencias_crm > 0 || divergencias > 0 {
        return Err("divergência de acesso encontrada; veja os logs".into());
    }
    Ok(())
}

fn ids_configurados(store: &str, modelo: &str) -> Result<Option<(String, String)>, &'static str> {
    match (store.is_empty(), modelo.is_empty()) {
        (true, true) => Ok(None),
        (false, false) => Ok(Some((store.to_string(), modelo.to_string()))),
        _ => Err("defina OPENFGA_STORE_ID e OPENFGA_MODEL_ID juntos"),
    }
}

#[cfg(test)]
mod testes_ids {
    use super::ids_configurados;

    #[test]
    fn configuracao_exige_par_completo_e_preserva_modelo_escolhido() {
        assert_eq!(ids_configurados("", ""), Ok(None));
        assert!(ids_configurados("store", "").is_err());
        assert!(ids_configurados("", "modelo").is_err());
        assert_eq!(
            ids_configurados("store", "modelo-fixado"),
            Ok(Some(("store".into(), "modelo-fixado".into())))
        );
    }
}
