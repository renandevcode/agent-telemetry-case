// Peças comuns das chamadas de rede: classificação de erro e espera entre retentativas.

use std::time::Duration;

// Teto da espera entre tentativas. Impede que uma configuração grande trave a tarefa.
const ESPERA_MAXIMA: Duration = Duration::from_secs(30);

/// Descrição curta e sem conteúdo do erro de rede, para registro e para o cliente.
pub fn descrever_erro_rede(erro: &reqwest::Error) -> String {
    if erro.is_timeout() {
        "tempo esgotado".into()
    } else if erro.is_connect() {
        "conexão indisponível".into()
    } else {
        "erro de rede".into()
    }
}

/// Espera antes da retentativa número `numero` (começa em 1): base, 2×base, 4×base...
pub fn espera_da_retentativa(base: Duration, numero: u64) -> Duration {
    let expoente = u32::try_from(numero.saturating_sub(1)).unwrap_or(u32::MAX);
    let fator = 2u32.saturating_pow(expoente);
    base.checked_mul(fator)
        .unwrap_or(ESPERA_MAXIMA)
        .min(ESPERA_MAXIMA)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn espera_dobra_a_cada_retentativa_e_tem_teto() {
        let base = Duration::from_millis(500);
        assert_eq!(espera_da_retentativa(base, 1), Duration::from_millis(500));
        assert_eq!(espera_da_retentativa(base, 2), Duration::from_millis(1000));
        assert_eq!(espera_da_retentativa(base, 200), ESPERA_MAXIMA);
    }
}
