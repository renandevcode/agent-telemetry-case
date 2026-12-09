// Funções puras compartilhadas pelos dois binários (driver de carga e ferramenta de alertas).
// Nada aqui faz rede nem lê arquivos: isso fica nos binários, e estas funções são testadas em isolamento.

use serde_json::{Value, json};
use std::path::PathBuf;

/// Cobertura por tarefa, inclusive para JSONL antigo sem os campos novos.
/// Soma conhecida é parcial; total só existe quando todas as tarefas têm o dado.
pub fn resumir_uso(registros: &[Value]) -> Value {
    let mut resumo = serde_json::Map::new();
    for campo in [
        "tokens_entrada",
        "tokens_saida",
        "tokens_cache",
        "tokens_raciocinio",
        "tokens_totais",
        "custo",
    ] {
        let mut conhecidos = 0usize;
        let mut soma_tokens = Some(0u64);
        let mut soma_custo = 0.0f64;
        for registro in registros {
            let uso = &registro["uso"];
            if campo == "custo" {
                if let Some(valor) = uso[campo].as_f64().filter(|v| v.is_finite() && *v >= 0.0) {
                    conhecidos += 1;
                    soma_custo += valor;
                }
            } else {
                let valor = if campo == "tokens_totais" {
                    uso["tokens_entrada"]
                        .as_u64()
                        .zip(uso["tokens_saida"].as_u64())
                        .and_then(|(entrada, saida)| entrada.checked_add(saida))
                } else {
                    uso[campo].as_u64()
                };
                if let Some(valor) = valor {
                    conhecidos += 1;
                    soma_tokens = soma_tokens.and_then(|soma| soma.checked_add(valor));
                }
            }
        }
        let soma = if conhecidos == 0 {
            Value::Null
        } else if campo == "custo" {
            json!(soma_custo)
        } else {
            json!(soma_tokens)
        };
        resumo.insert(campo.into(), json!({
            "tarefas_com_dado": conhecidos,
            "tarefas_sem_dado": registros.len() - conhecidos,
            "cobertura": if registros.is_empty() { None } else { Some(conhecidos as f64 / registros.len() as f64) },
            "soma_conhecida": soma,
            "total_completo": if conhecidos == registros.len() { soma } else { Value::Null },
        }));
    }
    Value::Object(resumo)
}

/// E-mail sintético e equipe da tarefa de índice `ordem`.
/// Regra fixa da E6: 5 equipes e 10 posições, então a tarefa `k` cai sempre no mesmo usuário.
pub fn email_da_tarefa(ordem: u64) -> (String, u64) {
    let equipe = ordem % 5 + 1;
    let posicao = (ordem / 5) % 10 + 1;
    (
        format!("usuario.t{equipe:02}.u{posicao:02}@example.invalid"),
        equipe,
    )
}

/// Carimbo UTC no formato ISO 8601 usado pelas evidências, por exemplo `2026-11-30T16:32:05.407+00:00`.
/// `milissegundos` escolhe entre precisão de milissegundo e de segundo.
pub fn carimbo_utc(epoch_ms: i64, milissegundos: bool) -> String {
    let segundos = epoch_ms.div_euclid(1000);
    let ms = epoch_ms.rem_euclid(1000);
    let dias = segundos.div_euclid(86_400);
    let resto = segundos.rem_euclid(86_400);
    let (ano, mes, dia) = civil_de_dias(dias);
    let (h, m, s) = (resto / 3600, resto % 3600 / 60, resto % 60);
    if milissegundos {
        format!("{ano:04}-{mes:02}-{dia:02}T{h:02}:{m:02}:{s:02}.{ms:03}+00:00")
    } else {
        format!("{ano:04}-{mes:02}-{dia:02}T{h:02}:{m:02}:{s:02}+00:00")
    }
}

/// Lê um carimbo `AAAA-MM-DDTHH:MM:SS` seguido de `+00:00` (o que `carimbo_utc` produz) e
/// devolve os segundos desde a época. Recusa outros fusos: as evidências são sempre UTC.
pub fn segundos_de_carimbo(texto: &str) -> Option<i64> {
    let base = texto.strip_suffix("+00:00")?;
    let (data, hora) = base.split_once('T')?;
    let mut d = data.split('-').map(|p| p.parse::<i64>().ok());
    let (ano, mes, dia) = (d.next()??, d.next()??, d.next()??);
    let mut h = hora.split(':').map(|p| p.parse::<i64>().ok());
    let (hh, mm, ss) = (h.next()??, h.next()??, h.next()??);
    Some(dias_de_civil(ano, mes, dia) * 86_400 + hh * 3600 + mm * 60 + ss)
}

/// Raiz do repositório: o diretório atual, que precisa conter `compose.yaml`.
/// Os scripts são rodados a partir da raiz (README); assim o caminho das evidências é o mesmo.
pub fn raiz_do_repositorio() -> Result<PathBuf, String> {
    let atual =
        std::env::current_dir().map_err(|e| format!("diretório atual indisponível: {e}"))?;
    if atual.join("compose.yaml").is_file() {
        Ok(atual)
    } else {
        Err("rode a partir da raiz do repositório (onde está o compose.yaml)".to_string())
    }
}

// Algoritmo de datas do calendário gregoriano (proleptic), sem biblioteca de datas.
// Referência: Howard Hinnant, "chrono-Compatible Low-Level Date Algorithms".
fn civil_de_dias(dias: i64) -> (i64, i64, i64) {
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dia = doy - (153 * mp + 2) / 5 + 1;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    let ano = yoe + era * 400 + i64::from(mes <= 2);
    (ano, mes, dia)
}

fn dias_de_civil(ano: i64, mes: i64, dia: i64) -> i64 {
    let y = if mes <= 2 { ano - 1 } else { ano };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if mes > 2 { mes - 3 } else { mes + 9 };
    let doy = (153 * mp + 2) / 5 + dia - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn email_segue_a_regra_da_e6() {
        assert_eq!(
            email_da_tarefa(0),
            ("usuario.t01.u01@example.invalid".to_string(), 1)
        );
        assert_eq!(
            email_da_tarefa(4),
            ("usuario.t05.u01@example.invalid".to_string(), 5)
        );
        // Ordem 5: volta para a equipe 1, na posição 2.
        assert_eq!(
            email_da_tarefa(5),
            ("usuario.t01.u02@example.invalid".to_string(), 1)
        );
        // Ordem 50: a posição volta para 1 depois de 10 posições.
        assert_eq!(email_da_tarefa(50).0, "usuario.t01.u01@example.invalid");
    }

    #[test]
    fn carimbo_com_milissegundos_e_segundos() {
        // 2026-11-30T16:32:05.407Z
        let dias = dias_de_civil(2026, 11, 30);
        let ms = (dias * 86_400 + 16 * 3600 + 32 * 60 + 5) * 1000 + 407;
        assert_eq!(carimbo_utc(ms, true), "2026-11-30T16:32:05.407+00:00");
        assert_eq!(carimbo_utc(ms, false), "2026-11-30T16:32:05+00:00");
    }

    #[test]
    fn carimbo_ida_e_volta() {
        for texto in [
            "2026-11-27T15:48:02+00:00",
            "2028-02-29T00:00:00+00:00",
            "1970-01-01T00:00:00+00:00",
        ] {
            let s = segundos_de_carimbo(texto).expect("carimbo válido");
            assert_eq!(carimbo_utc(s * 1000, false), texto);
        }
    }

    #[test]
    fn recusa_fuso_diferente_de_utc() {
        assert_eq!(segundos_de_carimbo("2026-11-30T16:32:05-03:00"), None);
        assert_eq!(segundos_de_carimbo("2026-11-30 16:32:05+00:00"), None);
    }
}
