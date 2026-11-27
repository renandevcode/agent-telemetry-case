use std::fmt;
use std::net::SocketAddr;

/// Configuração de um serviço HTTP, lida das variáveis de ambiente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceConfig {
    pub bind_addr: SocketAddr,
}

/// Erro de configuração. Guarda o valor recebido, que não é segredo nesta variável.
#[derive(Debug)]
pub enum ConfigError {
    InvalidBindAddr {
        value: String,
        source: std::net::AddrParseError,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::InvalidBindAddr { value, .. } => {
                write!(f, "BIND_ADDR inválido: {value:?}")
            }
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::InvalidBindAddr { source, .. } => Some(source),
        }
    }
}

impl ServiceConfig {
    /// Lê `BIND_ADDR`. Sem a variável, usa `default_bind`.
    pub fn from_env(default_bind: &str) -> Result<Self, ConfigError> {
        let raw = std::env::var("BIND_ADDR").unwrap_or_else(|_| default_bind.to_string());
        parse_bind_addr(&raw)
    }
}

/// Separado de `from_env` para testar sem mexer em variáveis globais do processo.
fn parse_bind_addr(raw: &str) -> Result<ServiceConfig, ConfigError> {
    let bind_addr = raw.parse().map_err(|source| ConfigError::InvalidBindAddr {
        value: raw.to_string(),
        source,
    })?;
    Ok(ServiceConfig { bind_addr })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aceita_endereco_valido() {
        let config = parse_bind_addr("127.0.0.1:8080").unwrap();
        assert_eq!(config.bind_addr.port(), 8080);
    }

    #[test]
    fn rejeita_endereco_invalido_com_valor_no_erro() {
        let error = parse_bind_addr("nao-e-endereco").unwrap_err();
        assert_eq!(error.to_string(), "BIND_ADDR inválido: \"nao-e-endereco\"");
    }
}
