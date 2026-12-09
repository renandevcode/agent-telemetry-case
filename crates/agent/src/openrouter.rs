// Cliente do OpenRouter (chat completions). Monta o corpo com modelo e provedor fixados,
// envia e lê a resposta. O uso de cada chamada é lido com `Option`: campo ausente vira
// None, exibido como "indisponível". Nunca vira zero.

use serde_json::{Value, json};

use crate::config::{self, Config};
use crate::ferramenta;
use crate::rede;

/// Resposta útil de uma chamada bem-sucedida.
pub struct RespostaModelo {
    /// ID da geração, usado depois para consultar o provedor efetivo.
    pub id: Option<String>,
    /// Mensagem do assistente exatamente como veio, com `tool_calls` quando houver.
    /// Ela volta ao histórico sem reescrita, para o tool_call_id bater.
    pub mensagem: Value,
    pub uso: Uso,
    /// Motivo de término da geração, em conjunto fixo: stop, length, tool_calls ou outro.
    pub motivo_fim: &'static str,
}

/// Uso de uma chamada. Todos os campos são opcionais porque o provedor pode omiti-los.
#[derive(Debug, Default, Clone, Copy)]
pub struct Uso {
    pub tokens_entrada: Option<u64>,
    pub tokens_saida: Option<u64>,
    pub tokens_cache: Option<u64>,
    pub tokens_raciocinio: Option<u64>,
    pub custo: Option<f64>,
}

/// Falha ao falar com o modelo. O texto (primeiro campo) pode trazer mensagem do provedor e
/// fica só no resultado da tarefa. O span grava apenas o código HTTP (segundo campo, quando
/// houve resposta) e a categoria fixa de `categoria()`.
#[derive(Debug)]
pub enum ErroModelo {
    /// Vale a pena tentar de novo: tempo esgotado, conexão, 429 ou 5xx.
    Transitorio(String, Option<u16>),
    /// Repetir não adianta: 4xx, resposta fora do formato, etc.
    Permanente(String, Option<u16>),
}

impl ErroModelo {
    /// Código HTTP da resposta do provedor. None quando não houve resposta (rede) ou o corpo
    /// veio fora do formato.
    pub fn codigo_http(&self) -> Option<u16> {
        match self {
            ErroModelo::Transitorio(_, codigo) | ErroModelo::Permanente(_, codigo) => *codigo,
        }
    }

    /// Categoria fixa para o span. Nunca contém texto do provedor.
    pub fn categoria(&self) -> &'static str {
        match self {
            ErroModelo::Transitorio(_, None) => "rede_ou_tempo",
            ErroModelo::Transitorio(_, Some(429)) => "http_429",
            ErroModelo::Transitorio(_, Some(_)) => "http_5xx",
            ErroModelo::Permanente(_, None) => "formato",
            ErroModelo::Permanente(_, Some(400..=499)) => "http_4xx",
            ErroModelo::Permanente(_, Some(_)) => "http_outro",
        }
    }
}

/// Corpo da requisição. Os parâmetros de geração e o provedor são fixados aqui.
pub fn corpo(config: &Config, mensagens: &[Value]) -> Value {
    json!({
        "model": config::MODELO,
        "messages": mensagens,
        "tools": [ferramenta::definicao()],
        "tool_choice": "auto",
        "temperature": 0,
        "seed": config::SEED,
        "max_tokens": config.max_tokens,
        // Raciocínio desligado de forma explícita; o provedor pode ignorar (melhor esforço).
        "reasoning": { "effort": "none" },
        // Sem fallback: se o provedor fixado não atender, a chamada falha em vez de trocar.
        "provider": {
            "only": [config::PROVEDOR],
            "allow_fallbacks": false,
            "require_parameters": true
        },
        "usage": { "include": true }
    })
}

/// Envia a conversa e lê a primeira escolha.
pub async fn chamar(
    http: &reqwest::Client,
    config: &Config,
    corpo: &Value,
) -> Result<RespostaModelo, ErroModelo> {
    let envio = http
        .post(format!("{}/chat/completions", config.openrouter_url))
        .bearer_auth(&config.openrouter_chave)
        .timeout(config.timeout_modelo)
        .json(corpo)
        .send()
        .await;
    let resposta =
        envio.map_err(|e| ErroModelo::Transitorio(rede::descrever_erro_rede(&e), None))?;

    let status = resposta.status();
    if status.as_u16() == 429 || status.is_server_error() {
        return Err(ErroModelo::Transitorio(
            format!("provedor respondeu {}", status.as_u16()),
            Some(status.as_u16()),
        ));
    }
    if !status.is_success() {
        return Err(ErroModelo::Permanente(
            format!("provedor respondeu {}", status.as_u16()),
            Some(status.as_u16()),
        ));
    }

    let json: Value = resposta.json().await.map_err(|e| {
        if e.is_decode() {
            ErroModelo::Permanente("resposta não é JSON válido".into(), None)
        } else {
            ErroModelo::Transitorio(rede::descrever_erro_rede(&e), None)
        }
    })?;

    let mensagem = json["choices"][0]["message"].clone();
    if mensagem.is_null() {
        return Err(ErroModelo::Permanente("resposta sem mensagem".into(), None));
    }
    Ok(RespostaModelo {
        id: json["id"].as_str().map(str::to_string),
        mensagem,
        uso: ler_uso(&json["usage"]),
        motivo_fim: motivo_fim(json["choices"][0]["finish_reason"].as_str()),
    })
}

// Conjunto fixo para o span e o contador: qualquer valor fora dos três conhecidos
// (ou ausente) vira "outro". Assim nenhum texto livre do provedor vai à telemetria.
pub fn motivo_fim(valor: Option<&str>) -> &'static str {
    match valor {
        Some("stop") => "stop",
        Some("length") => "length",
        Some("tool_calls") => "tool_calls",
        _ => "outro",
    }
}

// Campos ausentes viram None: `as_u64` e `as_f64` devolvem None para Null.
fn ler_uso(usage: &Value) -> Uso {
    Uso {
        tokens_entrada: usage["prompt_tokens"].as_u64(),
        tokens_saida: usage["completion_tokens"].as_u64(),
        tokens_cache: usage["prompt_tokens_details"]["cached_tokens"].as_u64(),
        tokens_raciocinio: usage["completion_tokens_details"]["reasoning_tokens"].as_u64(),
        custo: usage["cost"]
            .as_f64()
            .filter(|n| n.is_finite() && *n >= 0.0),
    }
}

/// Soma do uso de uma tarefa. Começa em zero. Um valor ausente em qualquer chamada torna o
/// total ausente: `None` contamina a soma, em vez de ser tratado como zero.
#[derive(Debug, Clone, Copy)]
pub struct Totais {
    pub tokens_entrada: Option<u64>,
    pub tokens_saida: Option<u64>,
    pub tokens_cache: Option<u64>,
    pub tokens_raciocinio: Option<u64>,
    pub custo: Option<f64>,
}

impl Totais {
    /// Uma tentativa sem resposta de uso pode ter sido cobrada. Os totais conhecidos
    /// continuam nos spans individuais; o total da tarefa não pode fingir ser completo.
    pub fn marcar_indisponivel(&mut self) {
        self.tokens_entrada = None;
        self.tokens_saida = None;
        self.tokens_cache = None;
        self.tokens_raciocinio = None;
        self.custo = None;
    }

    pub fn zerado() -> Self {
        Totais {
            tokens_entrada: Some(0),
            tokens_saida: Some(0),
            tokens_cache: Some(0),
            tokens_raciocinio: Some(0),
            custo: Some(0.0),
        }
    }

    pub fn somar(&mut self, uso: &Uso) {
        self.tokens_entrada = somar_u64(self.tokens_entrada, uso.tokens_entrada);
        self.tokens_saida = somar_u64(self.tokens_saida, uso.tokens_saida);
        self.tokens_cache = somar_u64(self.tokens_cache, uso.tokens_cache);
        self.tokens_raciocinio = somar_u64(self.tokens_raciocinio, uso.tokens_raciocinio);
        self.custo = somar_f64(self.custo, uso.custo);
    }

    pub fn para_json(&self) -> Value {
        json!({
            "tokens_entrada": json_u64(self.tokens_entrada),
            "tokens_saida": json_u64(self.tokens_saida),
            "tokens_cache": json_u64(self.tokens_cache),
            "tokens_raciocinio": json_u64(self.tokens_raciocinio),
            "custo": json_f64(self.custo),
        })
    }
}

fn somar_u64(acumulado: Option<u64>, valor: Option<u64>) -> Option<u64> {
    acumulado?.checked_add(valor?)
}

fn somar_f64(acumulado: Option<f64>, valor: Option<f64>) -> Option<f64> {
    let soma = acumulado? + valor?;
    (soma.is_finite() && soma >= 0.0).then_some(soma)
}

pub fn json_u64(valor: Option<u64>) -> Value {
    valor.map_or_else(|| json!("indisponível"), |n| json!(n))
}

pub fn json_f64(valor: Option<f64>) -> Value {
    valor.map_or_else(|| json!("indisponível"), |n| json!(n))
}

/// Texto para atributos de span, com a mesma regra de "indisponível".
pub fn texto_u64(valor: Option<u64>) -> String {
    valor.map_or_else(|| "indisponível".to_string(), |n| n.to_string())
}

pub fn texto_f64(valor: Option<f64>) -> String {
    valor.map_or_else(|| "indisponível".to_string(), |n| n.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custo_invalido_e_overflow_nao_viram_consumo_conhecido() {
        assert_eq!(ler_uso(&json!({"cost": -1})).custo, None);
        assert_eq!(somar_u64(Some(u64::MAX), Some(1)), None);
        assert_eq!(somar_f64(Some(f64::MAX), Some(f64::MAX)), None);
        assert_eq!(ler_uso(&json!({"cost": 0})).custo, Some(0.0));
    }

    #[test]
    fn uso_ausente_fica_indisponivel_e_nao_zero() {
        let uso = ler_uso(&Value::Null);
        assert_eq!(uso.tokens_entrada, None);
        assert_eq!(json_u64(uso.tokens_entrada), json!("indisponível"));
    }

    #[test]
    fn campo_ausente_contamina_o_total() {
        let mut totais = Totais::zerado();
        totais.somar(&Uso {
            tokens_entrada: Some(100),
            ..Uso::default()
        });
        totais.somar(&Uso::default());
        assert_eq!(totais.tokens_entrada, None);
        assert_eq!(totais.para_json()["tokens_entrada"], json!("indisponível"));
    }

    #[test]
    fn valores_presentes_se_somam() {
        let mut totais = Totais::zerado();
        for _ in 0..2 {
            totais.somar(&Uso {
                tokens_entrada: Some(100),
                tokens_saida: Some(20),
                tokens_cache: Some(0),
                tokens_raciocinio: Some(0),
                custo: Some(0.5),
            });
        }
        assert_eq!(totais.tokens_entrada, Some(200));
        assert_eq!(totais.custo, Some(1.0));
    }

    #[test]
    fn corpo_fixa_modelo_provedor_e_raciocinio() {
        let config = crate::config::config_de_teste("http://x", "http://y");
        let c = corpo(&config, &[]);
        assert_eq!(c["model"], config::MODELO);
        assert_eq!(c["provider"]["only"][0], config::PROVEDOR);
        assert_eq!(c["provider"]["allow_fallbacks"], false);
        assert_eq!(c["provider"]["require_parameters"], true);
        assert_eq!(c["reasoning"]["effort"], "none");
        assert_eq!(c["temperature"], 0);
        assert_eq!(c["seed"], 42);
        assert_eq!(c["tool_choice"], "auto");
    }

    #[test]
    fn motivo_fim_so_usa_o_conjunto_fixo() {
        assert_eq!(motivo_fim(Some("stop")), "stop");
        assert_eq!(motivo_fim(Some("length")), "length");
        assert_eq!(motivo_fim(Some("tool_calls")), "tool_calls");
        assert_eq!(motivo_fim(Some("content_filter")), "outro");
        assert_eq!(motivo_fim(Some("texto livre do provedor")), "outro");
        assert_eq!(motivo_fim(None), "outro");
    }

    #[test]
    fn categoria_do_erro_e_fixa_e_sem_texto_do_provedor() {
        let texto = || "mensagem do provedor".to_string();
        assert_eq!(
            ErroModelo::Transitorio(texto(), Some(429)).categoria(),
            "http_429"
        );
        assert_eq!(
            ErroModelo::Transitorio(texto(), Some(503)).categoria(),
            "http_5xx"
        );
        assert_eq!(
            ErroModelo::Transitorio(texto(), None).categoria(),
            "rede_ou_tempo"
        );
        assert_eq!(
            ErroModelo::Permanente(texto(), Some(401)).categoria(),
            "http_4xx"
        );
        assert_eq!(
            ErroModelo::Permanente(texto(), Some(302)).categoria(),
            "http_outro"
        );
        assert_eq!(ErroModelo::Permanente(texto(), None).categoria(), "formato");
        assert_eq!(
            ErroModelo::Permanente(texto(), Some(401)).codigo_http(),
            Some(401)
        );
        assert_eq!(ErroModelo::Transitorio(texto(), None).codigo_http(), None);
    }
}
