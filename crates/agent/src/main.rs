//! Serviço do agente. Expõe `POST /tasks` (E4) além de saúde e prontidão.
//! O loop de tool calling está em `agente.rs`; a API, em `http.rs`.

mod agente;
mod config;
mod ferramenta;
mod http;
mod metricas;
mod openrouter;
mod rede;

#[cfg(test)]
mod carga_busca;
#[cfg(test)]
mod isolamento;
#[cfg(test)]
mod telemetria;
#[cfg(test)]
mod testes;
#[cfg(test)]
mod trace_real;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // A configuração falha antes da telemetria: o erro aparece no stderr, sem valores secretos.
    let config = config::Config::do_ambiente()?;
    let bind = common::config::ServiceConfig::from_env("0.0.0.0:8080")?;
    let telemetry = telemetry::init("agent")?;
    // Cria os instrumentos já no arranque, para as séries zeradas existirem antes da primeira tarefa.
    metricas::iniciar();

    let http = reqwest::Client::builder().build()?;
    let estado = agente::Estado { http, config };
    let app = common::router().merge(http::rotas(estado));

    let result = common::serve(bind.bind_addr, app).await;

    // O encerramento acontece mesmo se o servidor tiver falhado, para não perder sinais.
    telemetry.shutdown();
    result.map_err(Into::into)
}
