// Funções puras compartilhadas pelos dois binários (driver de carga e ferramenta de alertas).
// Nada aqui faz rede nem lê arquivos: isso fica nos binários, e estas funções são testadas em isolamento.

use sha2::{Digest, Sha256};
use std::path::PathBuf;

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

/// Os 12 primeiros hexadecimais do SHA-256 do e-mail. É o `usuario_hash` que os arquivos de
/// evidência já gravam; mudar esta função quebra a comparação com as medidas anteriores.
pub fn hash_usuario(email: &str) -> String {
    let digest = Sha256::digest(email.as_bytes());
    digest.iter().take(6).map(|b| format!("{b:02x}")).collect()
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
    fn hash_tem_doze_hexadecimais_e_e_estavel() {
        let h = hash_usuario("usuario.t01.u01@example.invalid");
        assert_eq!(h.len(), 12);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(h, hash_usuario("usuario.t01.u01@example.invalid"));
        // Valor de referência calculado com `sha256sum` sobre a mesma string.
        assert_eq!(hash_usuario(""), "e3b0c44298fc");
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
