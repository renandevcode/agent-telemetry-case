// Cliente HTTP mínimo da API do OpenFGA. Usa a API REST diretamente, sem SDK,
// para que cada chamada seja visível no código e nos spans.

use std::collections::BTreeSet;
use std::error::Error;
use std::time::Duration;

use serde_json::{Value, json};
use std::sync::OnceLock;
use std::time::Instant;

use opentelemetry::metrics::Histogram;
use opentelemetry::{KeyValue, global};
use tracing::Instrument;
use uuid::Uuid;

// Duração de cada check, por decisão. Criado uma vez; o atributo tem só três valores fixos.
fn duracao_check() -> &'static Histogram<f64> {
    static HISTOGRAMA: OnceLock<Histogram<f64>> = OnceLock::new();
    HISTOGRAMA.get_or_init(|| {
        global::meter("atlas")
            .f64_histogram("atlas.authorization.duracao")
            .with_unit("s")
            .with_description("Duração de cada check no OpenFGA, por resultado")
            .build()
    })
}

// Tupla do OpenFGA: quem (`user`) tem qual `relation` sobre qual `object`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tuple {
    pub user: String,
    pub relation: &'static str,
    pub object: String,
}

// Escritas do OpenFGA aceitam no máximo 100 tuplas por requisição.
const WRITE_BATCH: usize = 100;

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
}

impl Client {
    /// Verifica a configuração usada pela busca, além da saúde do servidor. Um OpenFGA
    /// saudável com IDs antigos causava 503 só ao consultar o primeiro registro.
    pub async fn modelo_disponivel(&self, store: &str, modelo: &str) -> bool {
        let pedido = self
            .http
            .get(format!(
                "{}/stores/{store}/authorization-models/{modelo}",
                self.base
            ))
            .timeout(Duration::from_secs(2));
        match pedido.send().await {
            Ok(resposta) if resposta.status().is_success() => {
                match resposta.json::<Value>().await {
                    Ok(corpo) => corpo["authorization_model"]["id"].as_str() == Some(modelo),
                    Err(_) => false,
                }
            }
            _ => false,
        }
    }

    pub fn new(base: &str) -> Result<Self, reqwest::Error> {
        // Timeout explícito: o seed não pode ficar pendurado em uma chamada.
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_string(),
        })
    }

    // Espera o OpenFGA responder SERVING em /healthz antes de carregar.
    pub async fn wait_ready(&self, attempts: u32, delay: Duration) -> Result<(), Box<dyn Error>> {
        let mut attempt = 1;
        loop {
            let ok = match self.http.get(format!("{}/healthz", self.base)).send().await {
                Ok(resp) if resp.status().is_success() => {
                    let body = resp.text().await.unwrap_or_default();
                    body.contains("SERVING")
                }
                _ => false,
            };
            if ok {
                return Ok(());
            }
            if attempt >= attempts {
                return Err("OpenFGA não ficou pronto no tempo limite".into());
            }
            attempt += 1;
            tokio::time::sleep(delay).await;
        }
    }

    // Procura uma store pelo nome, percorrendo as páginas da listagem.
    pub async fn find_store(&self, name: &str) -> Result<Option<String>, Box<dyn Error>> {
        let mut token = String::new();
        loop {
            let url = format!(
                "{}/stores?page_size=100&continuation_token={}",
                self.base, token
            );
            let body: Value = self
                .http
                .get(url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            if let Some(stores) = body["stores"].as_array() {
                for store in stores {
                    if store["name"].as_str() == Some(name) {
                        return Ok(store["id"].as_str().map(str::to_string));
                    }
                }
            }
            match body["continuation_token"].as_str() {
                Some(next) if !next.is_empty() => token = next.to_string(),
                _ => return Ok(None),
            }
        }
    }

    pub async fn create_store(&self, name: &str) -> Result<String, Box<dyn Error>> {
        let body: Value = self
            .http
            .post(format!("{}/stores", self.base))
            .json(&json!({ "name": name }))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        body["id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "resposta sem id de store".into())
    }

    // ID do modelo mais recente da store, ou None se a store ainda não tem modelo.
    pub async fn latest_model(&self, store_id: &str) -> Result<Option<String>, Box<dyn Error>> {
        let body: Value = self
            .http
            .get(format!(
                "{}/stores/{store_id}/authorization-models?page_size=1",
                self.base
            ))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(body["authorization_models"][0]["id"]
            .as_str()
            .map(str::to_string))
    }

    pub async fn create_model(
        &self,
        store_id: &str,
        model: &Value,
    ) -> Result<String, Box<dyn Error>> {
        let body: Value = self
            .http
            .post(format!(
                "{}/stores/{store_id}/authorization-models",
                self.base
            ))
            .json(model)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        body["authorization_model_id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "resposta sem id de modelo".into())
    }

    // Grava as tuplas em lotes. `on_duplicate: ignore` torna a carga repetível: uma tupla
    // já existente não gera erro (verificado contra o OpenFGA 1.23.0).
    pub async fn write_tuples(
        &self,
        store_id: &str,
        model_id: &str,
        tuples: &[Tuple],
    ) -> Result<(), Box<dyn Error>> {
        for batch in tuples.chunks(WRITE_BATCH) {
            let keys: Vec<Value> = batch
                .iter()
                .map(|t| json!({ "user": t.user, "relation": t.relation, "object": t.object }))
                .collect();
            let body = json!({
                "writes": { "tuple_keys": keys, "on_duplicate": "ignore" },
                "authorization_model_id": model_id,
            });
            self.http
                .post(format!("{}/stores/{store_id}/write", self.base))
                .json(&body)
                .send()
                .await?
                .error_for_status()?;
        }
        Ok(())
    }

    // Check: o usuário tem `relation` sobre o objeto? É a consulta que a busca faz por
    // candidato. `object` no formato `record:<uuid>`; `user` no formato `user:<uuid>`.
    pub async fn check(
        &self,
        store_id: &str,
        model_id: &str,
        user: &str,
        relation: &str,
        object: &str,
    ) -> Result<bool, Box<dyn Error>> {
        let body = json!({
            "tuple_key": { "user": user, "relation": relation, "object": object },
            "authorization_model_id": model_id,
        });
        // Span cliente por check: duração e decisão, para a telemetria da busca (plano, seção 6).
        // O `.instrument` entra no span só enquanto o future é consultado. Um guard de
        // `span.enter()` mantido através do `.await` vazaria o span para outras tarefas.
        let span = tracing::info_span!(
            "openfga.check",
            "openfga.operation" = "check",
            "openfga.allowed" = tracing::field::Empty,
            "authorization.resultado" = tracing::field::Empty,
            "authorization.http_status" = tracing::field::Empty,
            "authorization.erro_categoria" = tracing::field::Empty,
            "otel.status_code" = tracing::field::Empty
        );
        let inicio = Instant::now();
        let decisao: Result<bool, Box<dyn Error>> = async {
            let resposta = self
                .http
                .post(format!("{}/stores/{store_id}/check", self.base))
                .json(&body)
                .send()
                .await
                .inspect_err(|erro| {
                    span.record(
                        "authorization.erro_categoria",
                        if erro.is_timeout() { "timeout" } else { "rede" },
                    );
                })?;
            let codigo = resposta.status();
            span.record("authorization.http_status", u64::from(codigo.as_u16()));
            if !codigo.is_success() {
                let corpo = resposta.json::<Value>().await.unwrap_or(Value::Null);
                let categoria = match corpo["code"].as_str() {
                    Some("store_id_not_found") => "store_inexistente",
                    Some("authorization_model_not_found") => "modelo_inexistente",
                    _ if codigo.is_server_error() => "http_5xx",
                    _ => "http_4xx",
                };
                span.record("authorization.erro_categoria", categoria);
                return Err("OpenFGA recusou a checagem".into());
            }
            let value: Value = resposta.json().await.inspect_err(|_| {
                span.record("authorization.erro_categoria", "formato");
            })?;
            let allowed = value["allowed"]
                .as_bool()
                .ok_or("resposta de check sem campo allowed")?;
            Ok(allowed)
        }
        .instrument(span.clone())
        .await;
        // Negar acesso não é erro: o span só vira ERROR quando o OpenFGA falha de fato.
        let rotulo: &'static str = match &decisao {
            Ok(allowed) => {
                span.record("openfga.allowed", *allowed);
                let rotulo = if *allowed { "permitido" } else { "negado" };
                span.record("authorization.resultado", rotulo);
                rotulo
            }
            Err(_) => {
                span.record("authorization.resultado", "erro");
                span.record("otel.status_code", "ERROR");
                "erro"
            }
        };
        duracao_check().record(
            inicio.elapsed().as_secs_f64(),
            &[KeyValue::new("authorization.resultado", rotulo)],
        );
        decisao
    }

    // Objetos `record` que o usuário pode ver, pela listagem em streaming. Diferente da
    // listagem comum, o streaming não tem o teto de 1.000 resultados (padrão do servidor).
    pub async fn viewable_records(
        &self,
        store_id: &str,
        model_id: &str,
        user_id: Uuid,
    ) -> Result<BTreeSet<Uuid>, Box<dyn Error>> {
        let body = json!({
            "type": "record",
            "relation": "viewer",
            "user": format!("user:{user_id}"),
            "authorization_model_id": model_id,
        });
        let text = self
            .http
            .post(format!(
                "{}/stores/{store_id}/streamed-list-objects",
                self.base
            ))
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;

        // Cada linha é um JSON: {"result":{"object":"record:<uuid>"}}.
        let mut out = BTreeSet::new();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let value: Value = serde_json::from_str(line)?;
            let object = value["result"]["object"]
                .as_str()
                .ok_or("linha sem objeto")?;
            let id = object
                .strip_prefix("record:")
                .ok_or("objeto que não é record")?;
            out.insert(Uuid::parse_str(id)?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, routing::post};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn prontidao_exige_modelo_configurado_e_resposta_valida() {
        use axum::routing::get;
        let app = Router::new().route(
            "/stores/loja/authorization-models/{modelo}",
            get(
                |axum::extract::Path(modelo): axum::extract::Path<String>| async move {
                    if modelo == "atual" {
                        (
                            axum::http::StatusCode::OK,
                            Json(json!({"authorization_model": {"id": "atual"}})),
                        )
                    } else {
                        (
                            axum::http::StatusCode::NOT_FOUND,
                            Json(json!({"code": "authorization_model_not_found"})),
                        )
                    }
                },
            ),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("porta");
        let endereco = listener.local_addr().expect("endereço");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let cliente = Client::new(&format!("http://{endereco}")).expect("cliente");
        assert!(cliente.modelo_disponivel("loja", "atual").await);
        assert!(!cliente.modelo_disponivel("loja", "antigo").await);
        assert!(!cliente.modelo_disponivel("inexistente", "atual").await);
    }

    #[tokio::test]
    async fn prontidao_recusa_corpo_invalido_id_divergente_e_timeout() {
        use axum::routing::get;
        let app = Router::new().route(
            "/stores/loja/authorization-models/{modelo}",
            get(
                |axum::extract::Path(modelo): axum::extract::Path<String>| async move {
                    match modelo.as_str() {
                        "lento" => {
                            tokio::time::sleep(Duration::from_secs(10)).await;
                            r#"{"authorization_model":{"id":"lento"}}"#
                        }
                        "divergente" => r#"{"authorization_model":{"id":"outro"}}"#,
                        _ => "nao e JSON",
                    }
                },
            ),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("porta");
        let endereco = listener.local_addr().expect("endereço");
        let servidor = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let cliente = Client::new(&format!("http://{endereco}")).expect("cliente");
        for modelo in ["invalido", "divergente", "lento"] {
            let pronto = tokio::time::timeout(
                Duration::from_secs(4),
                cliente.modelo_disponivel("loja", modelo),
            )
            .await
            .expect("sonda deve terminar dentro do limite curto");
            assert!(!pronto, "{modelo}");
        }
        servidor.abort();
    }

    // Servidor que responde só depois de um atraso, para o check ficar pendente.
    async fn decisao_atrasada() -> Json<Value> {
        tokio::time::sleep(Duration::from_millis(200)).await;
        Json(json!({"allowed": true}))
    }

    // Um guard de span mantido em `enter()` atravessando um `.await` vaza: enquanto o check
    // espera, outra tarefa do mesmo thread veria o span `openfga.check` como ativo.
    #[tokio::test]
    async fn span_do_check_nao_vaza_para_outras_tarefas_durante_a_espera() {
        let _subscriber = tracing::subscriber::set_default(tracing_subscriber::registry());

        let app = Router::new().route("/stores/{store}/check", post(decisao_atrasada));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("porta local");
        let addr = listener.local_addr().expect("endereço local");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let cliente = Client::new(&format!("http://{addr}")).expect("cliente");

        // Tarefa observadora: no mesmo thread (runtime current_thread do teste), pergunta
        // qual span está ativo enquanto o check espera a resposta.
        let observador = tokio::spawn(async {
            let mut nomes = Vec::new();
            for _ in 0..8 {
                tokio::time::sleep(Duration::from_millis(20)).await;
                nomes.push(tracing::Span::current().metadata().map(|m| m.name()));
            }
            nomes
        });

        let permitido = cliente
            .check("loja", "modelo", "user:x", "viewer", "record:y")
            .await
            .expect("check");
        assert!(permitido);
        let nomes = observador.await.expect("observador");
        assert!(
            nomes.iter().all(|n| *n != Some("openfga.check")),
            "span do check vazou para outra tarefa: {nomes:?}"
        );
    }
}
