// Serviço da busca autorizada (E3). Só recebe requisições da rede interna do Compose.
//
// Variáveis: DATABASE_URL (CRM), OPENFGA_URL, OPENFGA_STORE_ID, OPENFGA_MODEL_ID (impressos
// pelo `seed load`), CURSOR_HMAC_KEY (chave do cursor, separada, com ao menos 32 bytes) e
// BIND_ADDR. Nenhum desses valores é impresso.

mod busca;
mod cursor;
mod db;
mod http;
#[cfg(test)]
mod integracao;
mod metricas;

use std::env;
use std::error::Error;
use std::time::Duration;

use common::config::ServiceConfig;
use common::openfga::Client;

use crate::busca::Estado;

const CHAVE_MINIMA: usize = 32;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    if env::args().nth(1).as_deref() == Some("--check-ready") {
        return common::verificar_prontidao_local(8081).await;
    }
    let telemetry = telemetry::init("search-api")?;
    let result = run().await;
    if result.is_err() {
        // Sem a mensagem do erro: pode vir de biblioteca e trazer URL ou credencial.
        tracing::error!(
            erro.categoria = "inicializacao",
            "search-api terminou com erro"
        );
    }
    telemetry.shutdown();
    result
}

// Variável vazia conta como ausente. O Compose deixa store e modelo vazios até o `seed load`
// imprimir os IDs; sem esta checagem, `env::var` devolveria Ok("") e a busca subiria sem store.
fn variavel_obrigatoria(nome: &str) -> Result<String, String> {
    match env::var(nome) {
        Ok(valor) if !valor.is_empty() => Ok(valor),
        _ => Err(format!("{nome} não definido")),
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let config = ServiceConfig::from_env("0.0.0.0:8081")?;
    let database_url = env::var("DATABASE_URL").map_err(|_| "DATABASE_URL não definido")?;
    let openfga_url = env::var("OPENFGA_URL").map_err(|_| "OPENFGA_URL não definido")?;
    let store = variavel_obrigatoria("OPENFGA_STORE_ID")?;
    let modelo = variavel_obrigatoria("OPENFGA_MODEL_ID")?;
    let chave = env::var("CURSOR_HMAC_KEY").map_err(|_| "CURSOR_HMAC_KEY não definida")?;
    if chave.len() < CHAVE_MINIMA {
        return Err(format!("CURSOR_HMAC_KEY precisa de pelo menos {CHAVE_MINIMA} bytes").into());
    }

    // Espera banco e OpenFGA antes de aceitar tráfego.
    let pool = db::connect_with_retry(&database_url, 60, Duration::from_secs(2)).await?;
    let fga = Client::new(&openfga_url)?;
    fga.wait_ready(60, Duration::from_secs(2)).await?;

    let estado = Estado {
        pool,
        fga,
        store,
        modelo,
        chave: chave.into_bytes(),
    };
    let app = common::router().merge(http::rotas(estado));
    common::serve(config.bind_addr, app).await?;
    Ok(())
}
