// Cliente HTTP mínimo da API do OpenFGA. Usa a API REST diretamente, sem SDK,
// para que cada chamada seja visível no código e nos spans.

use std::collections::BTreeSet;
use std::error::Error;
use std::time::Duration;

use serde_json::{Value, json};
use uuid::Uuid;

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

    // Check: o usuário tem `relation` sobre o objeto? É a consulta que a busca fará por
    // candidato (E3). `object` no formato `record:<uuid>`; `user` no formato `user:<uuid>`.
    // Hoje só os testes de integração a chamam; a busca da E3 também usará.
    #[allow(dead_code)]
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
        let span = tracing::info_span!(
            "openfga.check",
            "openfga.operation" = "check",
            "openfga.allowed" = tracing::field::Empty
        );
        let _enter = span.enter();
        let value: Value = self
            .http
            .post(format!("{}/stores/{store_id}/check", self.base))
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let allowed = value["allowed"]
            .as_bool()
            .ok_or("resposta de check sem campo allowed")?;
        span.record("openfga.allowed", allowed);
        Ok(allowed)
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
