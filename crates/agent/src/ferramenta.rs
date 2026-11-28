// Ferramenta `search_records`: o schema que o modelo vê, a validação dos argumentos e a
// chamada HTTP à search-api.
//
// A identidade NÃO é argumento. O usuário vem da tarefa (cabeçalho `x-user-id`), e o modelo
// nunca escolhe quem está consultando.

use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::config::Config;
use crate::rede;

pub const NOME: &str = "search_records";
const TEXTO_MAXIMO: usize = 200;
const LIMITE_PADRAO: u64 = 20;
const LIMITE_MAXIMO: u64 = 100;
const CURSOR_MAXIMO: usize = 512;

// `deny_unknown_fields`: argumento fora do contrato vira erro, nunca é ignorado.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Argumentos {
    pub texto: Option<String>,
    pub status: Option<String>,
    pub valor_min: Option<String>,
    pub valor_max: Option<String>,
    pub fechamento_de: Option<String>,
    pub fechamento_ate: Option<String>,
    pub limite: Option<u64>,
    pub cursor: Option<String>,
}

/// Definição enviada ao modelo (formato de função do OpenAI, aceito pelo OpenRouter).
pub fn definicao() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": NOME,
            "description": "Busca registros do CRM que o usuário pode ver. Use para responder perguntas sobre registros. Todos os filtros são opcionais.",
            "parameters": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "texto": {"type": "string", "description": "Trecho a procurar no título, na empresa ou na descrição (até 200 caracteres)."},
                    "status": {"type": "string", "enum": ["open", "won", "lost"]},
                    "valor_min": {"type": "string", "description": "Valor mínimo, decimal com até duas casas, por exemplo \"1000\" ou \"1000.50\"."},
                    "valor_max": {"type": "string", "description": "Valor máximo, mesmo formato de valor_min."},
                    "fechamento_de": {"type": "string", "description": "Data de fechamento inicial no formato AAAA-MM-DD."},
                    "fechamento_ate": {"type": "string", "description": "Data de fechamento final no formato AAAA-MM-DD."},
                    "limite": {"type": "integer", "minimum": 1, "maximum": 100, "description": "Quantos registros trazer. Padrão 20."},
                    "cursor": {"type": "string", "description": "Cursor devolvido pela busca anterior, para a página seguinte. Copie exatamente."}
                }
            }
        }
    })
}

/// Valida os argumentos. Devolve o motivo em uma frase curta, que vai ao modelo.
pub fn validar(args: &Argumentos) -> Result<(), &'static str> {
    if let Some(texto) = &args.texto
        && texto.chars().count() > TEXTO_MAXIMO
    {
        return Err("texto passa de 200 caracteres");
    }
    if let Some(status) = &args.status
        && !["open", "won", "lost"].contains(&status.as_str())
    {
        return Err("status deve ser open, won ou lost");
    }
    for valor in [&args.valor_min, &args.valor_max].into_iter().flatten() {
        if !valor_valido(valor) {
            return Err("valor deve ser decimal com até duas casas");
        }
    }
    for data in [&args.fechamento_de, &args.fechamento_ate]
        .into_iter()
        .flatten()
    {
        if !data_valida(data) {
            return Err("data deve estar no formato AAAA-MM-DD");
        }
    }
    if let Some(limite) = args.limite
        && !(1..=LIMITE_MAXIMO).contains(&limite)
    {
        return Err("limite deve estar entre 1 e 100");
    }
    if let Some(cursor) = &args.cursor
        && (cursor.is_empty() || cursor.len() > CURSOR_MAXIMO)
    {
        return Err("cursor vazio ou longo demais");
    }
    Ok(())
}

// Mesmas regras da search-api, que valida de novo (duas camadas, de propósito).
fn valor_valido(v: &str) -> bool {
    let mut partes = v.splitn(2, '.');
    let inteiro = partes.next().unwrap_or("");
    let decimal = partes.next();
    !inteiro.is_empty()
        && inteiro.bytes().all(|b| b.is_ascii_digit())
        && inteiro.len() <= 12
        && decimal
            .is_none_or(|d| (1..=2).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
}

fn data_valida(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// Nomes dos filtros usados, sem valores. É o que vai para a telemetria.
pub fn tipos_de_filtro(args: &Argumentos) -> String {
    let presentes = [
        ("texto", args.texto.is_some()),
        ("status", args.status.is_some()),
        ("valor_min", args.valor_min.is_some()),
        ("valor_max", args.valor_max.is_some()),
        ("fechamento_de", args.fechamento_de.is_some()),
        ("fechamento_ate", args.fechamento_ate.is_some()),
    ];
    presentes
        .iter()
        .filter(|(_, usado)| *usado)
        .map(|(nome, _)| *nome)
        .collect::<Vec<_>>()
        .join(",")
}

/// Corpo da requisição à search-api: filtros, limite e cursor.
pub fn corpo(args: &Argumentos) -> Value {
    let mut filtros = Map::new();
    if let Some(v) = &args.texto {
        filtros.insert("texto".into(), json!(v));
    }
    if let Some(v) = &args.status {
        filtros.insert("status".into(), json!(v));
    }
    if let Some(v) = &args.valor_min {
        filtros.insert("valor_min".into(), json!(v));
    }
    if let Some(v) = &args.valor_max {
        filtros.insert("valor_max".into(), json!(v));
    }
    if let Some(v) = &args.fechamento_de {
        filtros.insert("fechamento_de".into(), json!(v));
    }
    if let Some(v) = &args.fechamento_ate {
        filtros.insert("fechamento_ate".into(), json!(v));
    }
    let mut corpo = json!({
        "filtros": filtros,
        "limite": args.limite.unwrap_or(LIMITE_PADRAO),
    });
    if let Some(cursor) = &args.cursor {
        corpo["cursor"] = json!(cursor);
    }
    corpo
}

/// Erro da busca, já classificado para a retentativa.
#[derive(Debug)]
pub enum ErroBusca {
    /// Tempo, conexão, 429 ou 5xx: vale tentar de novo.
    Transitorio(String),
    /// 403 da search-api: o usuário não existe no CRM.
    UsuarioInvalido,
    /// Outros 4xx: o contrato entre agente e busca não bate. Repetir não adianta.
    Permanente(String),
}

/// Chama `POST /records/search` com a identidade da tarefa no cabeçalho.
pub async fn buscar(
    http: &reqwest::Client,
    config: &Config,
    usuario: Uuid,
    corpo: &Value,
) -> Result<Value, ErroBusca> {
    let envio = http
        .post(format!("{}/records/search", config.search_url))
        .header("x-user-id", usuario.to_string())
        .timeout(config.timeout_busca)
        .json(corpo)
        .send()
        .await;
    let resposta = envio.map_err(|e| ErroBusca::Transitorio(rede::descrever_erro_rede(&e)))?;

    let status = resposta.status();
    if status.is_success() {
        return resposta.json::<Value>().await.map_err(|e| {
            if e.is_decode() {
                ErroBusca::Permanente("resposta da busca não é JSON".into())
            } else {
                ErroBusca::Transitorio(rede::descrever_erro_rede(&e))
            }
        });
    }
    match status.as_u16() {
        403 => Err(ErroBusca::UsuarioInvalido),
        429 => Err(ErroBusca::Transitorio("busca respondeu 429".into())),
        code if status.is_server_error() => {
            Err(ErroBusca::Transitorio(format!("busca respondeu {code}")))
        }
        code => Err(ErroBusca::Permanente(format!("busca respondeu {code}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(json: &str) -> Argumentos {
        serde_json::from_str(json).expect("argumentos de teste")
    }

    #[test]
    fn campo_fora_do_contrato_e_recusado_pelo_deserializador() {
        let r: Result<Argumentos, _> = serde_json::from_str(r#"{"sql":"1=1"}"#);
        assert!(r.is_err());
        let r: Result<Argumentos, _> = serde_json::from_str(r#"{"user_id":"x"}"#);
        assert!(r.is_err(), "identidade nunca é argumento");
    }

    #[test]
    fn argumentos_validos_passam() {
        let a = args(
            r#"{"status":"open","valor_min":"1000.50","fechamento_de":"2026-01-31","limite":5}"#,
        );
        assert!(validar(&a).is_ok());
    }

    #[test]
    fn argumentos_invalidos_sao_recusados_com_motivo() {
        for (json, motivo) in [
            (
                r#"{"status":"archived"}"#,
                "status deve ser open, won ou lost",
            ),
            (
                r#"{"valor_min":"10,50"}"#,
                "valor deve ser decimal com até duas casas",
            ),
            (
                r#"{"fechamento_ate":"31/01/2026"}"#,
                "data deve estar no formato AAAA-MM-DD",
            ),
            (r#"{"limite":0}"#, "limite deve estar entre 1 e 100"),
            (r#"{"limite":101}"#, "limite deve estar entre 1 e 100"),
        ] {
            assert_eq!(validar(&args(json)), Err(motivo), "{json}");
        }
    }

    #[test]
    fn corpo_so_leva_filtros_presentes() {
        let a = args(r#"{"status":"won","limite":3}"#);
        let c = corpo(&a);
        assert_eq!(c["filtros"], json!({"status": "won"}));
        assert_eq!(c["limite"], 3);
        assert!(c.get("cursor").is_none());
    }

    #[test]
    fn telemetria_recebe_so_os_nomes_dos_filtros() {
        let a = args(r#"{"texto":"segredo do cliente","status":"open"}"#);
        assert_eq!(tipos_de_filtro(&a), "texto,status");
        assert!(!tipos_de_filtro(&a).contains("segredo"));
    }
}
