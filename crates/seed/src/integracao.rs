// Testes de integração da autorização (plano, E2). Rodam contra o PostgreSQL e o OpenFGA
// reais, com a carga do `seed load` já feita. Por isso estão marcados com #[ignore]:
// `cargo test` normal não os executa. Ver README, seção "Testes de integração".
//
// Dados: índices fixos do gerador (ver dataset.rs). Ex.: ds.users[0] é do time-01;
// ds.records[0] é um privado do time-01; ds.records[1000] é um privado do time-02;
// ds.records[2900] é público (time-03). Cada teste confirma a visibilidade e o time
// antes de checar, para que um índice errado falhe com mensagem clara.

use std::env;
use std::time::Duration;

use uuid::Uuid;

use crate::STORE_NAME;
use crate::dataset::{self, Dataset};
use crate::db;
use common::openfga::Client;

struct Ambiente {
    ds: Dataset,
    fga: Client,
    store: String,
    model: String,
}

async fn ambiente() -> Ambiente {
    let openfga_url = env::var("OPENFGA_URL").expect("OPENFGA_URL precisa estar definido");
    let fga = Client::new(&openfga_url).expect("cliente HTTP do OpenFGA");
    fga.wait_ready(10, Duration::from_secs(1))
        .await
        .expect("OpenFGA deve estar pronto");
    let store = fga
        .find_store(STORE_NAME)
        .await
        .expect("consulta de store")
        .expect("store não existe: rode `seed load` antes dos testes");
    let model = fga
        .latest_model(&store)
        .await
        .expect("consulta de modelo")
        .expect("store sem modelo de autorização");
    Ambiente {
        ds: dataset::generate(),
        fga,
        store,
        model,
    }
}

// Pergunta ao OpenFGA se o usuário pode ver o registro (relação `viewer`).
async fn pode_ver(amb: &Ambiente, user_id: Uuid, record_id: Uuid) -> bool {
    amb.fga
        .check(
            &amb.store,
            &amb.model,
            &format!("user:{user_id}"),
            "viewer",
            &format!("record:{record_id}"),
        )
        .await
        .expect("check no OpenFGA")
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn privado_do_proprio_time_e_permitido() {
    let amb = ambiente().await;
    let usuario = &amb.ds.users[0];
    let registro = &amb.ds.records[0];
    assert_eq!(registro.visibility, "team", "índice 0 deve ser privado");
    assert_eq!(
        registro.team_id, usuario.team_id,
        "índice 0 deve ser do time do usuário 0"
    );
    assert!(
        pode_ver(&amb, usuario.id, registro.id).await,
        "privado do próprio time deve ser permitido"
    );
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn privado_de_outro_time_e_negado_nos_dois_sentidos() {
    let amb = ambiente().await;
    // Usuário do time-01 tentando um privado do time-02.
    let usuario_t1 = &amb.ds.users[0];
    let registro_t2 = &amb.ds.records[1000];
    assert_eq!(registro_t2.visibility, "team");
    assert_ne!(registro_t2.team_id, usuario_t1.team_id);
    assert!(
        !pode_ver(&amb, usuario_t1.id, registro_t2.id).await,
        "privado de outro time deve ser negado"
    );

    // Sentido inverso: usuário do time-02 tentando um privado do time-01.
    let usuario_t2 = &amb.ds.users[10];
    let registro_t1 = &amb.ds.records[0];
    assert_ne!(registro_t1.team_id, usuario_t2.team_id);
    assert!(
        !pode_ver(&amb, usuario_t2.id, registro_t1.id).await,
        "negação deve valer no sentido inverso"
    );
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn registro_publico_e_permitido_para_qualquer_time() {
    let amb = ambiente().await;
    let registro = &amb.ds.records[2900];
    assert_eq!(
        registro.visibility, "public",
        "índice 2900 deve ser público"
    );
    // Um usuário do próprio time do registro e outro de um time diferente.
    assert!(pode_ver(&amb, amb.ds.users[20].id, registro.id).await);
    assert!(pode_ver(&amb, amb.ds.users[0].id, registro.id).await);
}

#[tokio::test]
#[ignore = "integração: requer PostgreSQL e OpenFGA com a carga do seed"]
async fn usuario_inexistente_e_rejeitado() {
    let amb = ambiente().await;
    let database_url = env::var("DATABASE_URL").expect("DATABASE_URL precisa estar definido");
    let pool = db::connect_with_retry(&database_url, 5, Duration::from_secs(1))
        .await
        .expect("conexão com o PostgreSQL");
    let fantasma = Uuid::nil();
    assert!(
        !db::user_exists(&pool, fantasma)
            .await
            .expect("consulta de usuário"),
        "CRM deve rejeitar o usuário"
    );
    // Sem vínculo, o OpenFGA também nega qualquer registro: não há fallback que libere acesso.
    assert!(!pode_ver(&amb, fantasma, amb.ds.records[0].id).await);
}
