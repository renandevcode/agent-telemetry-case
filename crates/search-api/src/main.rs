//! Serviço da API de busca. Nesta etapa (E1) expõe só saúde e prontidão.
//! A busca com banco e autorização entra na E3.

use common::config::ServiceConfig;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = ServiceConfig::from_env("0.0.0.0:8081")?;
    let telemetry = telemetry::init("search-api")?;

    let result = common::serve(config.bind_addr, common::router()).await;

    telemetry.shutdown();
    result.map_err(Into::into)
}
