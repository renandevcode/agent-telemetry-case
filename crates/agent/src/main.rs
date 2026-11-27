//! Serviço do agente. Nesta etapa (E1) expõe só saúde e prontidão.
//! O loop de tool calling entra na E4.

use common::config::ServiceConfig;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = ServiceConfig::from_env("0.0.0.0:8080")?;
    let telemetry = telemetry::init("agent")?;

    let result = common::serve(config.bind_addr, common::router()).await;

    // O encerramento acontece mesmo se o servidor tiver falhado, para não perder sinais.
    telemetry.shutdown();
    result.map_err(Into::into)
}
