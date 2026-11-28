// Configuração do agente. Limites e prazos seguem o plano (E4) e podem ser trocados por
// variável de ambiente. Modelo e provedor não são configuráveis: trocá-los exige mudança de
// código e registro no WORKLOG.
//
// A struct não implementa Debug de propósito: ela guarda a chave do OpenRouter, e nenhum
// log ou erro pode imprimi-la.

use std::env;
use std::fmt;
use std::time::Duration;

pub const MODELO: &str = "mistralai/mistral-small-2603";
pub const PROVEDOR: &str = "mistral/zdr";
// Melhor esforço do provedor, não garantia: reprodutibilidade é tratada como tal no relatório.
pub const SEED: u64 = 42;

const OPENROUTER_URL_PADRAO: &str = "https://openrouter.ai/api/v1";
const SEARCH_URL_PADRAO: &str = "http://search-api:8081";

#[derive(Clone)]
pub struct Config {
    pub openrouter_url: String,
    pub openrouter_chave: String,
    pub search_url: String,
    pub max_chamadas_modelo: u64,
    pub max_buscas: u64,
    pub max_pergunta_chars: usize,
    pub max_tokens: u64,
    pub retentativas: u64,
    pub espera_base: Duration,
    pub timeout_total: Duration,
    pub timeout_modelo: Duration,
    pub timeout_busca: Duration,
}

/// Erro de configuração. A mensagem nomeia a variável, nunca o valor dela.
#[derive(Debug)]
pub struct ErroConfig(String);

impl fmt::Display for ErroConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ErroConfig {}

impl Config {
    /// Lê o ambiente. `OPENROUTER_API_KEY` é obrigatória; o resto tem padrão.
    pub fn do_ambiente() -> Result<Self, ErroConfig> {
        let chave = env::var("OPENROUTER_API_KEY").unwrap_or_default();
        if chave.trim().is_empty() {
            return Err(ErroConfig("OPENROUTER_API_KEY não está definida".into()));
        }
        Ok(Config {
            openrouter_url: env::var("OPENROUTER_URL")
                .unwrap_or_else(|_| OPENROUTER_URL_PADRAO.into()),
            openrouter_chave: chave,
            search_url: env::var("SEARCH_API_URL").unwrap_or_else(|_| SEARCH_URL_PADRAO.into()),
            max_chamadas_modelo: ler_numero("AGENT_MAX_CHAMADAS_MODELO", 6)?,
            max_buscas: ler_numero("AGENT_MAX_BUSCAS", 4)?,
            max_pergunta_chars: usize::try_from(ler_numero("AGENT_MAX_PERGUNTA_CHARS", 1000)?)
                .unwrap_or(usize::MAX),
            max_tokens: ler_numero("AGENT_MAX_TOKENS", 512)?,
            retentativas: ler_numero("AGENT_RETENTATIVAS", 2)?,
            espera_base: Duration::from_millis(ler_numero("AGENT_ESPERA_BASE_MS", 500)?),
            timeout_total: Duration::from_secs(ler_numero("AGENT_TIMEOUT_TOTAL_S", 120)?),
            timeout_modelo: Duration::from_secs(ler_numero("AGENT_TIMEOUT_MODELO_S", 60)?),
            timeout_busca: Duration::from_secs(ler_numero("AGENT_TIMEOUT_BUSCA_S", 10)?),
        })
    }
}

// Lê um inteiro não negativo. Ausente usa o padrão; inválido é erro com o nome da variável.
fn ler_numero(nome: &str, padrao: u64) -> Result<u64, ErroConfig> {
    match env::var(nome) {
        Err(_) => Ok(padrao),
        Ok(valor) => valor
            .parse::<u64>()
            .map_err(|_| ErroConfig(format!("{nome} deve ser um inteiro não negativo"))),
    }
}

/// Configuração para testes: aponta para servidores locais e encurta as esperas.
#[cfg(test)]
pub fn config_de_teste(openrouter_url: &str, search_url: &str) -> Config {
    Config {
        openrouter_url: openrouter_url.to_string(),
        openrouter_chave: "chave-de-teste".to_string(),
        search_url: search_url.to_string(),
        max_chamadas_modelo: 6,
        max_buscas: 4,
        max_pergunta_chars: 1000,
        max_tokens: 512,
        retentativas: 2,
        espera_base: Duration::from_millis(1),
        timeout_total: Duration::from_secs(20),
        timeout_modelo: Duration::from_secs(5),
        timeout_busca: Duration::from_secs(5),
    }
}
