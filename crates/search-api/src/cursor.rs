// Cursor da busca: opaco, sem estado no servidor, vinculado ao usuário e aos filtros.
//
// Formato: base64url(corpo) "." base64url(HMAC-SHA256(chave, usuário "|" corpo)).
// O corpo é "v1|<fingerprint dos filtros>|<posição>". A posição é quantos candidatos
// já foram examinados (inclusive os negados), na ordem estável por `id`. Não guardamos
// o ID do último candidato: ele poderia ser de um registro negado ao usuário.
//
// Limitação aceita (plano, seção 4): a posição revela, indiretamente, quantos candidatos
// foram negados. Base64url é codificação, não sigilo; por isso o agente deve manter o
// cursor fora do prompt do modelo.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

// Erro único para todo cursor inválido: malformado, assinatura ruim, de outro usuário,
// de outros filtros. Não diz qual dos casos foi, para não ajudar a sondar.
#[derive(Debug, PartialEq, Eq)]
pub struct CursorInvalido;

// Fingerprint dos filtros: SHA-256 (hex) de uma representação canônica já escapada.
pub fn fingerprint(canonico: &str) -> String {
    Sha256::digest(canonico.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn assinatura(chave: &[u8], usuario: &str, corpo: &str) -> Result<Vec<u8>, CursorInvalido> {
    // HMAC aceita chave de qualquer tamanho; o erro aqui não deveria ocorrer, e se ocorrer
    // o cursor não é emitido.
    let mut mac = HmacSha256::new_from_slice(chave).map_err(|_| CursorInvalido)?;
    mac.update(usuario.as_bytes());
    mac.update(b"|");
    mac.update(corpo.as_bytes());
    Ok(mac.finalize().into_bytes().to_vec())
}

pub fn codificar(
    chave: &[u8],
    usuario: &str,
    fingerprint: &str,
    posicao: u64,
) -> Result<String, CursorInvalido> {
    let corpo = format!("v1|{fingerprint}|{posicao}");
    let assinada = assinatura(chave, usuario, &corpo)?;
    Ok(format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(corpo),
        URL_SAFE_NO_PAD.encode(assinada)
    ))
}

// Devolve a posição se o cursor é íntegro, é deste usuário e é destes filtros.
pub fn decodificar(
    chave: &[u8],
    usuario: &str,
    fingerprint_esperado: &str,
    token: &str,
) -> Result<u64, CursorInvalido> {
    let (corpo_b64, assinatura_b64) = token.split_once('.').ok_or(CursorInvalido)?;
    let corpo = URL_SAFE_NO_PAD
        .decode(corpo_b64)
        .map_err(|_| CursorInvalido)?;
    let assinatura_recebida = URL_SAFE_NO_PAD
        .decode(assinatura_b64)
        .map_err(|_| CursorInvalido)?;
    let corpo = String::from_utf8(corpo).map_err(|_| CursorInvalido)?;

    // Verifica a assinatura antes de ler qualquer campo. verify_slice compara em tempo constante.
    let mut mac = HmacSha256::new_from_slice(chave).map_err(|_| CursorInvalido)?;
    mac.update(usuario.as_bytes());
    mac.update(b"|");
    mac.update(corpo.as_bytes());
    mac.verify_slice(&assinatura_recebida)
        .map_err(|_| CursorInvalido)?;

    let partes: Vec<&str> = corpo.split('|').collect();
    match partes.as_slice() {
        ["v1", fingerprint, posicao] if *fingerprint == fingerprint_esperado => {
            posicao.parse::<u64>().map_err(|_| CursorInvalido)
        }
        _ => Err(CursorInvalido),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAVE: &[u8] = b"chave-de-teste-com-mais-de-32-bytes-xx";

    #[test]
    fn ida_e_volta_preserva_a_posicao() {
        let fp = fingerprint("filtros");
        let token = codificar(CHAVE, "usuario-a", &fp, 1234).expect("codifica");
        assert_eq!(decodificar(CHAVE, "usuario-a", &fp, &token), Ok(1234));
    }

    #[test]
    fn outro_usuario_e_rejeitado() {
        let fp = fingerprint("filtros");
        let token = codificar(CHAVE, "usuario-a", &fp, 10).expect("codifica");
        assert_eq!(
            decodificar(CHAVE, "usuario-b", &fp, &token),
            Err(CursorInvalido)
        );
    }

    #[test]
    fn outros_filtros_sao_rejeitados() {
        let token = codificar(CHAVE, "usuario-a", &fingerprint("filtros-1"), 10).expect("codifica");
        assert_eq!(
            decodificar(CHAVE, "usuario-a", &fingerprint("filtros-2"), &token),
            Err(CursorInvalido)
        );
    }

    #[test]
    fn posicao_adulterada_e_rejeitada() {
        let fp = fingerprint("filtros");
        let token = codificar(CHAVE, "usuario-a", &fp, 10).expect("codifica");
        // Troca o corpo por outro de posição maior, mantendo a assinatura antiga.
        let (_, assinatura) = token.split_once('.').expect("tem ponto");
        let corpo_forjado = URL_SAFE_NO_PAD.encode(format!("v1|{fp}|999"));
        let forjado = format!("{corpo_forjado}.{assinatura}");
        assert_eq!(
            decodificar(CHAVE, "usuario-a", &fp, &forjado),
            Err(CursorInvalido)
        );
    }

    #[test]
    fn chave_diferente_e_rejeitada() {
        let fp = fingerprint("filtros");
        let token = codificar(CHAVE, "usuario-a", &fp, 10).expect("codifica");
        let outra = b"outra-chave-com-mais-de-32-bytes-yyyy";
        assert_eq!(
            decodificar(outra, "usuario-a", &fp, &token),
            Err(CursorInvalido)
        );
    }

    #[test]
    fn formatos_invalidos_sao_rejeitados() {
        let fp = fingerprint("filtros");
        for ruim in ["", "sem-ponto", "@@@.@@@", "a.b", "."] {
            assert_eq!(
                decodificar(CHAVE, "usuario-a", &fp, ruim),
                Err(CursorInvalido),
                "entrada {ruim:?}"
            );
        }
    }

    #[test]
    fn fingerprint_e_determinstico_e_distingue_entradas() {
        assert_eq!(fingerprint("x"), fingerprint("x"));
        assert_ne!(fingerprint("x"), fingerprint("y"));
    }
}
