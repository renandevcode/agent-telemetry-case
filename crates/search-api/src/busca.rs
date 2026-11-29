// Lógica da busca autorizada. Para cada candidato, um check no OpenFGA decide se o
// registro volta. Falha do OpenFGA aborta a busca inteira: nada é liberado por fallback.

use std::time::Instant;

use common::openfga::Client;
use serde::Serialize;
use sqlx::PgPool;
use tracing::{Instrument, Span};
use uuid::Uuid;

use crate::cursor::{self, CursorInvalido};
use crate::db::{self, FiltrosSql, Registro};
use crate::metricas;

pub const LIMITE_PADRAO: usize = 20;
pub const LIMITE_MAXIMO: usize = 100;
// Candidatos examinados por chamada. Acima disso, a busca devolve o que tem e um cursor.
pub const ORCAMENTO_PADRAO: usize = 500;
// Tamanho do lote lido do banco. Não afeta o resultado: só o número de idas ao banco.
const TAMANHO_LOTE: usize = 50;
const TEXTO_MAXIMO: usize = 200;
const STATUS_VALIDOS: [&str; 3] = ["open", "won", "lost"];

#[derive(Debug)]
pub enum ErroBusca {
    FiltroInvalido(&'static str),
    CursorInvalido,
    UsuarioInvalido,
    Autorizacao,
    // Sem o erro do sqlx: a mensagem do banco pode trazer valores. Só a categoria existe.
    Banco,
}

impl From<CursorInvalido> for ErroBusca {
    fn from(_: CursorInvalido) -> Self {
        ErroBusca::CursorInvalido
    }
}

// Filtros recebidos do cliente. Todos opcionais.
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filtros {
    pub texto: Option<String>,
    pub status: Option<String>,
    pub valor_min: Option<String>,
    pub valor_max: Option<String>,
    pub fechamento_de: Option<String>,
    pub fechamento_ate: Option<String>,
}

impl Filtros {
    pub fn validar(&self) -> Result<(), ErroBusca> {
        if let Some(t) = &self.texto {
            if t.chars().count() > TEXTO_MAXIMO {
                return Err(ErroBusca::FiltroInvalido("texto longo demais"));
            }
            // NUL e outros controles não existem em texto do PostgreSQL: recusar aqui evita 500.
            if t.chars().any(char::is_control) {
                return Err(ErroBusca::FiltroInvalido("texto com caractere de controle"));
            }
        }
        if let Some(s) = &self.status
            && !STATUS_VALIDOS.contains(&s.as_str())
        {
            return Err(ErroBusca::FiltroInvalido("status inválido"));
        }
        for valor in [&self.valor_min, &self.valor_max].into_iter().flatten() {
            if !valor_valido(valor) {
                return Err(ErroBusca::FiltroInvalido("valor inválido"));
            }
        }
        for data in [&self.fechamento_de, &self.fechamento_ate]
            .into_iter()
            .flatten()
        {
            if !data_valida(data) {
                return Err(ErroBusca::FiltroInvalido("data inválida"));
            }
        }
        Ok(())
    }

    // Representação canônica para o fingerprint. JSON escapa cada valor, então duas
    // combinações diferentes de filtros nunca produzem a mesma string.
    pub fn canonico(&self) -> String {
        let campos = [
            &self.texto,
            &self.status,
            &self.valor_min,
            &self.valor_max,
            &self.fechamento_de,
            &self.fechamento_ate,
        ];
        serde_json::to_string(&campos).unwrap_or_default()
    }
}

// Valor monetário: dígitos, com no máximo duas casas decimais. Ex.: "10", "10.5", "10.50".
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

// Data no formato AAAA-MM-DD. O banco confirma a data real; aqui só o formato.
fn data_valida(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && data_real(d)
}

// Data que existe no calendário (ano bissexto incluso). O formato já foi checado.
fn data_real(d: &str) -> bool {
    let ano = d.get(0..4).and_then(|v| v.parse::<u32>().ok());
    let mes = d.get(5..7).and_then(|v| v.parse::<u32>().ok());
    let dia = d.get(8..10).and_then(|v| v.parse::<u32>().ok());
    let (Some(ano), Some(mes), Some(dia)) = (ano, mes, dia) else {
        return false;
    };
    let bissexto = ano % 4 == 0 && (ano % 100 != 0 || ano % 400 == 0);
    let dias = match mes {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if bissexto => 29,
        2 => 28,
        _ => return false,
    };
    (1..=dias).contains(&dia)
}

// Padrão LIKE com % em volta; escapa \, % e _ do texto do usuário.
fn padrao_like(texto: &str) -> String {
    let escapado: String = texto
        .chars()
        .flat_map(|c| match c {
            '\\' | '%' | '_' => vec!['\\', c],
            outro => vec![outro],
        })
        .collect();
    format!("%{escapado}%")
}

#[derive(Clone)]
pub struct Estado {
    pub pool: PgPool,
    pub fga: Client,
    pub store: String,
    pub modelo: String,
    pub chave: Vec<u8>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Resposta {
    pub registros: Vec<Registro>,
    pub proximo_cursor: Option<String>,
    pub interrompido_por_orcamento: bool,
}

/// Rótulo curto do resultado, para span e métrica. Nunca contém texto do cliente.
fn rotulo(erro: &ErroBusca) -> &'static str {
    match erro {
        ErroBusca::FiltroInvalido(_) => "filtro_invalido",
        ErroBusca::CursorInvalido => "cursor_invalido",
        ErroBusca::UsuarioInvalido => "usuario_invalido",
        ErroBusca::Autorizacao => "falha_autorizacao",
        ErroBusca::Banco => "falha_banco",
    }
}

// Como o laço de candidatos terminou. Decide o que fazer depois do lote.
enum Parada {
    Continuar,
    Limite,
    Orcamento,
}

pub async fn buscar(
    estado: &Estado,
    usuario: Uuid,
    filtros: &Filtros,
    limite: usize,
    cursor: Option<&str>,
    orcamento: usize,
) -> Result<Resposta, ErroBusca> {
    let inicio = Instant::now();
    let span = tracing::info_span!(
        "busca.registros",
        "busca.examinados" = tracing::field::Empty,
        "busca.retornados" = tracing::field::Empty,
        "busca.negados" = tracing::field::Empty,
        "busca.interrompida" = tracing::field::Empty,
        "busca.checks" = tracing::field::Empty,
        "busca.resultado" = tracing::field::Empty,
        "otel.status_code" = tracing::field::Empty
    );
    // O corpo roda dentro do span só enquanto é consultado. Não usamos `span.enter()` aqui:
    // um guard mantido através dos `.await` vazaria o span para outras tarefas.
    let resultado = corpo(estado, usuario, filtros, limite, cursor, orcamento, &span)
        .instrument(span.clone())
        .await;
    match &resultado {
        Ok(_) => {
            span.record("busca.resultado", "ok");
            metricas::duracao_busca("ok", inicio.elapsed());
        }
        Err(erro) => {
            let nome = rotulo(erro);
            span.record("busca.resultado", nome);
            // Falha de dependência é erro operacional. Pedido inválido ou usuário inexistente, não.
            if matches!(erro, ErroBusca::Autorizacao | ErroBusca::Banco) {
                span.record("otel.status_code", "ERROR");
            }
            metricas::duracao_busca(nome, inicio.elapsed());
        }
    }
    resultado
}

async fn corpo(
    estado: &Estado,
    usuario: Uuid,
    filtros: &Filtros,
    limite: usize,
    cursor: Option<&str>,
    orcamento: usize,
    span: &Span,
) -> Result<Resposta, ErroBusca> {
    filtros.validar()?;
    if limite == 0 || limite > LIMITE_MAXIMO {
        return Err(ErroBusca::FiltroInvalido("limite fora de 1 a 100"));
    }
    {
        let mut conexao = db::conexao(&estado.pool)
            .await
            .map_err(|_| ErroBusca::Banco)?;
        if !db::usuario_existe(&mut conexao, usuario)
            .await
            .map_err(|_| ErroBusca::Banco)?
        {
            return Err(ErroBusca::UsuarioInvalido);
        }
    }

    let usuario_txt = usuario.to_string();
    let fingerprint = cursor::fingerprint(&filtros.canonico());
    let mut posicao = match cursor {
        None => 0,
        Some(token) => cursor::decodificar(&estado.chave, &usuario_txt, &fingerprint, token)?,
    };

    let padrao = filtros.texto.as_deref().map(padrao_like);
    let sql = FiltrosSql {
        status: filtros.status.as_deref(),
        padrao_texto: padrao.as_deref(),
        valor_min: filtros.valor_min.as_deref(),
        valor_max: filtros.valor_max.as_deref(),
        fechamento_de: filtros.fechamento_de.as_deref(),
        fechamento_ate: filtros.fechamento_ate.as_deref(),
    };

    let mut registros = Vec::with_capacity(limite);
    let mut examinados = 0usize;
    let mut interrompido = false;
    let mut fim = false;

    'paginas: loop {
        if registros.len() == limite {
            break;
        }
        if examinados >= orcamento {
            interrompido = true;
            break;
        }
        // Uma conexão por lote: o span db.acquire mostra a espera por conexão.
        let lote = {
            let mut conexao = db::conexao(&estado.pool)
                .await
                .map_err(|_| ErroBusca::Banco)?;
            db::candidatos(&mut conexao, &sql, posicao as i64, TAMANHO_LOTE as i64)
                .await
                .map_err(|_| ErroBusca::Banco)?
        };
        if lote.is_empty() {
            fim = true;
            break;
        }
        let tamanho_lote = lote.len();

        // Fase de autorização deste lote: um check por candidato, em sequência.
        let fase = tracing::info_span!(
            "authorization.phase",
            "busca.checks" = tracing::field::Empty
        );
        let mut parada = Parada::Continuar;
        let mut checks_no_lote = 0u64;
        async {
            for candidato in lote {
                if registros.len() == limite {
                    parada = Parada::Limite;
                    break;
                }
                if examinados >= orcamento {
                    parada = Parada::Orcamento;
                    break;
                }
                examinados += 1;
                posicao += 1;
                checks_no_lote += 1;
                if autorizado(estado, usuario, candidato.id).await? {
                    registros.push(candidato);
                }
            }
            Ok::<(), ErroBusca>(())
        }
        .instrument(fase.clone())
        .await?;
        fase.record("busca.checks", checks_no_lote);

        match parada {
            Parada::Limite => break 'paginas,
            Parada::Orcamento => {
                interrompido = true;
                break 'paginas;
            }
            Parada::Continuar => {}
        }
        if tamanho_lote < TAMANHO_LOTE {
            fim = true;
            break;
        }
    }

    let permitidos = registros.len();
    span.record("busca.examinados", examinados as u64);
    span.record("busca.retornados", permitidos as u64);
    span.record("busca.negados", (examinados - permitidos) as u64);
    span.record("busca.checks", examinados as u64);
    span.record("busca.interrompida", interrompido);
    metricas::candidatos(permitidos as u64, (examinados - permitidos) as u64);
    if interrompido {
        metricas::interrompida();
    }

    let proximo_cursor = if fim {
        None
    } else {
        Some(cursor::codificar(
            &estado.chave,
            &usuario_txt,
            &fingerprint,
            posicao,
        )?)
    };
    Ok(Resposta {
        registros,
        proximo_cursor,
        interrompido_por_orcamento: interrompido,
    })
}

// Um check por candidato. Erro do OpenFGA vira erro da busca, sem o detalhe: a mensagem
// do provedor não entra em log nem em resposta (plano, seção 7).
async fn autorizado(estado: &Estado, usuario: Uuid, registro: Uuid) -> Result<bool, ErroBusca> {
    estado
        .fga
        .check(
            &estado.store,
            &estado.modelo,
            &format!("user:{usuario}"),
            "viewer",
            &format!("record:{registro}"),
        )
        .await
        .map_err(|_| ErroBusca::Autorizacao)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valores_aceitam_so_decimal_com_ate_duas_casas() {
        for ok in ["0", "10", "10.5", "10.50", "999999999999"] {
            assert!(valor_valido(ok), "{ok} deve ser aceito");
        }
        for ruim in ["", ".5", "10.", "10.555", "1e3", "-1", "10,50", "abc"] {
            assert!(!valor_valido(ruim), "{ruim:?} deve ser recusado");
        }
    }

    #[test]
    fn datas_exigem_formato_aaaa_mm_dd() {
        assert!(data_valida("2026-01-31"));
        for ruim in ["2026-1-31", "31/01/2026", "2026-01-3", "20260131"] {
            assert!(!data_valida(ruim), "{ruim} deve ser recusada");
        }
    }

    #[test]
    fn datas_impossiveis_sao_recusadas() {
        for ruim in [
            "2026-02-31",
            "2026-02-29",
            "2026-13-01",
            "2026-00-10",
            "2026-04-31",
        ] {
            assert!(!data_valida(ruim), "{ruim} não existe no calendário");
        }
        for ok in ["2028-02-29", "2026-02-28", "2026-12-31"] {
            assert!(data_valida(ok), "{ok} existe");
        }
    }

    #[test]
    fn texto_com_nul_ou_controle_e_recusado() {
        for ruim in ["a\u{0}b", "linha\nnova", "tab\tx"] {
            let f = Filtros {
                texto: Some(ruim.into()),
                ..Filtros::default()
            };
            assert!(
                matches!(f.validar(), Err(ErroBusca::FiltroInvalido(_))),
                "{ruim:?}"
            );
        }
        let ok = Filtros {
            texto: Some("consultoria jurídica".into()),
            ..Filtros::default()
        };
        assert!(ok.validar().is_ok());
    }

    #[test]
    fn status_fora_do_dominio_e_recusado() {
        let f = Filtros {
            status: Some("archived".into()),
            ..Filtros::default()
        };
        assert!(matches!(f.validar(), Err(ErroBusca::FiltroInvalido(_))));
    }

    #[test]
    fn texto_do_usuario_e_escapado_no_like() {
        assert_eq!(padrao_like("50%_off\\x"), "%50\\%\\_off\\\\x%");
        assert_eq!(padrao_like("abc"), "%abc%");
    }

    // Nenhum SQL livre: um campo fora do contrato é recusado antes de qualquer consulta.
    #[test]
    fn campo_desconhecido_nos_filtros_e_recusado() {
        let r: Result<Filtros, _> = serde_json::from_str(r#"{"sql":"1=1"}"#);
        assert!(r.is_err());
    }

    #[test]
    fn canonico_distingue_combinacoes_com_separador_no_valor() {
        let a = Filtros {
            texto: Some("x|status=won".into()),
            ..Filtros::default()
        };
        let b = Filtros {
            texto: Some("x".into()),
            status: Some("won".into()),
            ..Filtros::default()
        };
        assert_ne!(a.canonico(), b.canonico());
    }
}
