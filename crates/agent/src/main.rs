//! Serviço do agente. Expõe `POST /tasks` (E4) além de saúde e prontidão.
//! O loop de tool calling está em `agente.rs`; a API, em `http.rs`.

mod agente;
mod config;
mod ferramenta;
mod http;
mod metricas;
mod openrouter;
mod rede;
mod registro;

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
    let comando = std::env::args().nth(1);
    if comando.as_deref() == Some("--check-ready") {
        return common::verificar_prontidao_local(8080).await;
    }
    let banco = std::env::var("DATABASE_URL")
        .map_err(|_| std::io::Error::other("DATABASE_URL não definida"))?;
    let registro = registro::Registro::conectar(&banco).await.map_err(|_| {
        std::io::Error::other("registro de tarefas indisponível; verifique banco e migrações")
    })?;
    // Consultas de auditoria sem chave do modelo e sem devolver conteúdo de usuário.
    if comando.as_deref() == Some("--resumo-tarefas") {
        println!(
            "{}",
            registro
                .resumo()
                .await
                .map_err(|_| std::io::Error::other("consulta de coorte indisponível"))?
        );
        return Ok(());
    }
    if comando.as_deref() == Some("--consultar-tarefa") {
        let pedido = std::env::args()
            .nth(2)
            .and_then(|s| uuid::Uuid::parse_str(&s).ok())
            .ok_or_else(|| std::io::Error::other("informe um request_id UUID"))?;
        println!(
            "{}",
            registro
                .consultar(pedido)
                .await
                .map_err(|_| std::io::Error::other("consulta de tarefa indisponível"))?
        );
        return Ok(());
    }
    // A configuração falha antes da telemetria: o erro aparece no stderr, sem valores secretos.
    let config = config::Config::do_ambiente()?;
    let bind = common::config::ServiceConfig::from_env("0.0.0.0:8080")?;
    let telemetry = telemetry::init("agent")?;
    // Cria os instrumentos já no arranque, para as séries zeradas existirem antes da primeira tarefa.
    metricas::iniciar();

    let http = reqwest::Client::builder().build()?;
    let reconciliacao = tokio::spawn(registro::manter(registro.clone()));
    let estado = agente::Estado {
        http,
        config,
        registro: Some(registro),
    };
    let app = common::router().merge(http::rotas(estado));

    let result = common::serve(bind.bind_addr, app).await;
    reconciliacao.abort();
    let _ = reconciliacao.await;

    // O encerramento acontece mesmo se o servidor tiver falhado, para não perder sinais.
    telemetry.shutdown();
    result.map_err(Into::into)
}
