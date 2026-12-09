// Ferramenta dos alertas (E9), em Rust. Substitui carga/alertas_e9.py.
//
// Uso (na raiz do repositório):
//   cargo run -p carga --bin alertas -- --validar     consulta o intervalo no Prometheus (sem gasto) e cruza com as rodadas
//   cargo run -p carga --bin alertas -- --aplicar     aplica o grupo pela API de provisioning do Grafana
//   cargo run -p carga --bin alertas -- --conferir    compara o YAML com o que o Grafana tem, campo a campo
//   cargo run -p carga --bin alertas -- --estados     imprime o estado de cada alerta e acrescenta evidence/e9/estados.jsonl
//
// O arquivo infra/lgtm/alertas-atlas.yaml é a fonte: as expressões são lidas dele, e a API recebe o mesmo conteúdo.
// As consultas vão ao Grafana publicado em 127.0.0.1 (porta GRAFANA_PORT, padrão 3000). Usuário e senha vêm de
// GRAFANA_USUARIO e GRAFANA_SENHA; o padrão é o da imagem do Grafana, e a senha nunca é impressa.

use carga::{carimbo_utc, raiz_do_repositorio, segundos_de_carimbo};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

// Início do Prometheus no lgtm (uptime do contêiner), usado como começo da consulta de validação.
const PROM_INICIO: &str = "2026-11-28T23:10:00+00:00";
const PASTA: &str = "Atlas";

struct Grafana {
    cliente: reqwest::Client,
    base: String,
    usuario: String,
    senha: String,
}

impl Grafana {
    fn nova() -> Result<Self, String> {
        let porta = std::env::var("GRAFANA_PORT").unwrap_or_else(|_| "3000".to_string());
        Ok(Self {
            cliente: reqwest::Client::new(),
            base: std::env::var("GRAFANA_URL")
                .unwrap_or_else(|_| format!("http://127.0.0.1:{porta}")),
            usuario: std::env::var("GRAFANA_USUARIO").unwrap_or_else(|_| "admin".to_string()),
            senha: std::env::var("GRAFANA_SENHA").unwrap_or_else(|_| "admin".to_string()),
        })
    }

    /// GET com parâmetros de consulta. Erro traz o código HTTP, nunca o corpo da resposta.
    async fn get(&self, caminho: &str, query: &[(&str, String)]) -> Result<Value, String> {
        let url = reqwest::Url::parse_with_params(&format!("{}{caminho}", self.base), query)
            .map_err(|e| format!("URL inválida: {e}"))?;
        let resp = self
            .cliente
            .get(url)
            .basic_auth(&self.usuario, Some(&self.senha))
            .send()
            .await
            .map_err(|e| format!("GET {caminho} falhou: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("GET {caminho} respondeu {}", resp.status()));
        }
        resp.json()
            .await
            .map_err(|e| format!("resposta de {caminho} inválida: {e}"))
    }

    async fn envia(
        &self,
        metodo: reqwest::Method,
        caminho: &str,
        corpo: &Value,
    ) -> Result<Value, String> {
        let resp = self
            .cliente
            .request(metodo, format!("{}{caminho}", self.base))
            .basic_auth(&self.usuario, Some(&self.senha))
            .json(corpo)
            .send()
            .await
            .map_err(|e| format!("envio para {caminho} falhou: {e}"))?;
        let status = resp.status();
        let texto = resp.text().await.unwrap_or_default();
        println!("resposta do Grafana: {status}");
        Ok(serde_json::from_str(&texto).unwrap_or(Value::Null))
    }
}

/// Grupo de regras do arquivo, como JSON. O YAML é a fonte; nada é escrito de volta.
fn grupo(raiz: &Path) -> Result<Value, String> {
    let texto = std::fs::read_to_string(raiz.join("infra/lgtm/alertas-atlas.yaml"))
        .map_err(|e| format!("não consegui ler alertas-atlas.yaml: {e}"))?;
    let yaml: serde_yaml::Value =
        serde_yaml::from_str(&texto).map_err(|e| format!("YAML inválido: {e}"))?;
    let json = serde_json::to_value(&yaml).map_err(|e| e.to_string())?;
    let grupo = json["groups"][0].clone();
    if grupo.is_null() {
        return Err("arquivo sem grupo de regras".to_string());
    }
    Ok(grupo)
}

fn regras(grupo: &Value) -> Vec<Value> {
    grupo["rules"].as_array().cloned().unwrap_or_default()
}

fn expressao(regra: &Value) -> &str {
    regra["data"][0]["model"]["expr"].as_str().unwrap_or("")
}

/// Janela de uma rodada da evidência: início, fim (segundos), nome da pasta e contagem por status.
struct Rodada {
    ini: i64,
    fim: i64,
    nome: String,
    por_status: Value,
}

fn rodadas(raiz: &Path) -> Result<Vec<Rodada>, String> {
    let mut itens = Vec::new();
    for base in ["e6", "e8"] {
        let pasta = raiz.join("evidence").join(base);
        let Ok(entradas) = std::fs::read_dir(&pasta) else {
            continue;
        };
        let mut nomes: Vec<PathBuf> = entradas.filter_map(|e| e.ok().map(|e| e.path())).collect();
        nomes.sort();
        for dir in nomes {
            let arquivo = dir.join("resumo.json");
            let Ok(texto) = std::fs::read_to_string(&arquivo) else {
                continue;
            };
            let r: Value =
                serde_json::from_str(&texto).map_err(|e| format!("{}: {e}", arquivo.display()))?;
            let ini = r["inicio_run_utc"].as_str().and_then(segundos_de_carimbo);
            let fim = r["fim_run_utc"].as_str().and_then(segundos_de_carimbo);
            let (Some(ini), Some(fim)) = (ini, fim) else {
                return Err(format!(
                    "{}: carimbo de início ou fim inválido",
                    arquivo.display()
                ));
            };
            itens.push(Rodada {
                ini,
                fim,
                nome: dir
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                por_status: r.get("por_status").cloned().unwrap_or(json!({})),
            });
        }
    }
    itens.sort_by(|a, b| (a.ini, a.fim, &a.nome).cmp(&(b.ini, b.fim, &b.nome)));
    Ok(itens)
}

/// Data e hora curta em UTC, por exemplo `11-30 16:32`.
fn rotulo_utc(segundos: f64) -> String {
    let s = carimbo_utc((segundos as i64) * 1000, false);
    format!("{} {}", &s[5..10], &s[11..16])
}

fn minutos(segundos: i64) -> f64 {
    (segundos as f64 / 60.0 * 10.0).round() / 10.0
}

/// Intervalos contíguos (passo de 60 s) em que a condição é verdadeira.
fn sequencias(pontos: &[f64]) -> Vec<(f64, f64)> {
    let mut saida = Vec::new();
    let mut inicio: Option<(f64, f64)> = None;
    for &t in pontos {
        match inicio {
            None => inicio = Some((t, t)),
            Some((a, ant)) if t - ant > 90.0 => {
                saida.push((a, ant));
                inicio = Some((t, t));
            }
            Some((a, _)) => inicio = Some((a, t)),
        }
    }
    if let Some(fim) = inicio {
        saida.push(fim);
    }
    saida
}

/// Prometheus recusa consultas com mais de 11 mil pontos por série. Com passo de 60 s, a janela
/// de validação (desde 28/11) passa desse limite, então a consulta é dividida em blocos.
const PONTOS_POR_BLOCO: i64 = 5_000;

/// Pontos em que a expressão é verdadeira, no intervalo [inicio, fim] com passo de 60 s.
async fn consulta(g: &Grafana, expr: &str, inicio: i64, fim: i64) -> Result<Vec<f64>, String> {
    let mut pontos = Vec::new();
    let mut ini = inicio;
    while ini <= fim {
        let fim_bloco = (ini + 60 * (PONTOS_POR_BLOCO - 1)).min(fim);
        let dados = g
            .get(
                "/api/datasources/proxy/uid/prometheus/api/v1/query_range",
                &[
                    ("query", expr.to_string()),
                    ("start", ini.to_string()),
                    ("end", fim_bloco.to_string()),
                    ("step", "60".to_string()),
                ],
            )
            .await?;
        if let Some(pares) = dados["data"]["result"][0]["values"].as_array() {
            pontos.extend(pares.iter().filter_map(instante_verdadeiro));
        }
        // O próximo bloco começa no passo seguinte: sem pontos repetidos nem buracos.
        ini = fim_bloco + 60;
    }
    Ok(pontos)
}

// Comparações PromQL com `bool` retornam também pontos com valor zero.
// Eles significam condição falsa e não podem formar uma janela de disparo.
fn instante_verdadeiro(ponto: &Value) -> Option<f64> {
    let valor = ponto[1].as_str()?.parse::<f64>().ok()?;
    (valor.is_finite() && valor > 0.0)
        .then(|| ponto[0].as_f64())
        .flatten()
}

async fn validar(g: &Grafana, raiz: &Path, saida: &Path) -> Result<(), String> {
    let fim = now_s();
    let inicio = segundos_de_carimbo(PROM_INICIO).ok_or("PROM_INICIO inválido")?;
    let janelas = rodadas(raiz)?;
    let mut resultado = serde_json::Map::new();
    for regra in regras(&grupo(raiz)?) {
        let uid = regra["uid"].as_str().unwrap_or("").to_string();
        let titulo = regra["title"].as_str().unwrap_or("");
        let para = regra["for"].as_str().unwrap_or("");
        let para_s: i64 = match para {
            "5m" => 300,
            "10m" => 600,
            outro => return Err(format!("duração de for não tratada: {outro}")),
        };
        let pontos = consulta(g, expressao(&regra), inicio, fim).await?;
        let mut resumo = Vec::new();
        println!("\n== {titulo}  (for {para})");
        for (a, b) in sequencias(&pontos) {
            let (a, b) = (a as i64, b as i64);
            let dur = b - a + 60;
            let mut rotulos: Vec<&str> = janelas
                .iter()
                .filter(|r| r.ini <= b + 60 && r.fim >= a)
                .map(|r| r.nome.as_str())
                .collect();
            rotulos.sort();
            rotulos.dedup();
            let dispara = dur >= para_s;
            let marca = if dispara {
                "DISPARA (passa do for)"
            } else {
                "curta: volta ao normal antes do for"
            };
            println!(
                "   {} -> {}  {} min  {marca}",
                rotulo_utc(a as f64),
                rotulo_utc(b as f64),
                minutos(dur)
            );
            println!(
                "      rodadas sobrepostas: {}",
                if rotulos.is_empty() {
                    "-".to_string()
                } else {
                    rotulos.join(", ")
                }
            );
            resumo.push(json!({
                "inicio": rotulo_utc(a as f64), "fim": rotulo_utc(b as f64), "minutos": minutos(dur),
                "dispara_apos_for": dispara, "rodadas": rotulos,
            }));
        }
        if resumo.is_empty() {
            println!("   condição nunca verdadeira no período");
        }
        resultado.insert(
            uid,
            json!({"for": para, "pontos_verdadeiros": pontos.len(), "intervalos": resumo}),
        );
    }
    println!("\nRodadas da evidência (janela UTC, status):");
    for r in &janelas {
        println!(
            "   {} -> {}  {}  {}",
            rotulo_utc(r.ini as f64),
            rotulo_utc(r.fim as f64),
            r.nome,
            r.por_status
        );
    }
    if let Some(pai) = saida.parent() {
        std::fs::create_dir_all(pai).map_err(|e| format!("não criei a pasta de saída: {e}"))?;
    }
    let texto =
        serde_json::to_string_pretty(&Value::Object(resultado)).map_err(|e| e.to_string())?;
    std::fs::write(saida, format!("{texto}\n"))
        .map_err(|e| format!("não gravei {}: {e}", saida.display()))?;
    println!("gravado: {}", saida.display());
    Ok(())
}

async fn aplicar(g: &Grafana, raiz: &Path) -> Result<(), String> {
    let grupo = grupo(raiz)?;
    let nome_grupo = grupo["name"].as_str().unwrap_or("").to_string();
    // A pasta é criada se faltar. Se já existe, usa a existente.
    let pastas = g.get("/api/folders", &[]).await?;
    let uid = match pastas
        .as_array()
        .and_then(|p| p.iter().find(|f| f["title"] == PASTA))
    {
        Some(f) => f["uid"].as_str().unwrap_or("").to_string(),
        None => {
            let criada = g
                .envia(
                    reqwest::Method::POST,
                    "/api/folders",
                    &json!({"title": PASTA}),
                )
                .await?;
            criada["uid"].as_str().unwrap_or("").to_string()
        }
    };
    let mut corpo_regras = Vec::new();
    for r in regras(&grupo) {
        corpo_regras.push(json!({
            "uid": r["uid"], "title": r["title"], "condition": r["condition"], "data": r["data"],
            "noDataState": r["noDataState"], "execErrState": r["execErrState"], "for": r["for"],
            "labels": r["labels"], "annotations": r["annotations"], "folderUID": uid,
            "ruleGroup": nome_grupo, "orgID": 1,
        }));
    }
    let corpo = json!({"title": nome_grupo, "interval": 60, "rules": corpo_regras});
    let caminho = format!("/api/v1/provisioning/folder/{uid}/rule-groups/{nome_grupo}");
    g.envia(reqwest::Method::PUT, &caminho, &corpo).await?;
    println!("grupo enviado: {nome_grupo}, pasta: {PASTA}");
    Ok(())
}

/// Compara regra a regra: título, expressão, for, rótulos, anotações e noData/execErr.
/// Devolve o número de divergências.
async fn conferir(g: &Grafana, raiz: &Path) -> Result<usize, String> {
    let lidas = g.get("/api/v1/provisioning/alert-rules", &[]).await?;
    let no_grafana: Vec<Value> = lidas.as_array().cloned().unwrap_or_default();
    let mut erros = 0;
    for r in regras(&grupo(raiz)?) {
        let uid = r["uid"].as_str().unwrap_or("");
        let Some(l) = no_grafana.iter().find(|x| x["uid"] == uid) else {
            println!("FALTA no Grafana: {uid}");
            erros += 1;
            continue;
        };
        let campos = [
            ("title", r["title"].clone(), l["title"].clone()),
            (
                "expr",
                json!(expressao(&r)),
                l["data"][0]["model"]["expr"].clone(),
            ),
            ("for", r["for"].clone(), l["for"].clone()),
            ("labels", r["labels"].clone(), l["labels"].clone()),
            (
                "annotations",
                r["annotations"].clone(),
                l["annotations"].clone(),
            ),
            (
                "noDataState",
                r["noDataState"].clone(),
                l["noDataState"].clone(),
            ),
            (
                "execErrState",
                r["execErrState"].clone(),
                l["execErrState"].clone(),
            ),
        ];
        let mut igual = true;
        for (campo, no_arquivo, no_painel) in &campos {
            if no_arquivo != no_painel {
                igual = false;
                erros += 1;
                println!("DIFERENTE {uid} {campo}");
            }
        }
        println!("{uid}: {}", if igual { "igual" } else { "divergente" });
    }
    println!("divergências: {erros}");
    Ok(erros)
}

async fn estados(g: &Grafana) -> Result<(), String> {
    let lido = g.get("/api/prometheus/grafana/api/v1/rules", &[]).await?;
    let agora = carimbo_utc(now_s() * 1000, false);
    let mut linhas = Vec::new();
    for grupo in lido["data"]["groups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        for r in grupo["rules"].as_array().cloned().unwrap_or_default() {
            let nome = r["name"].as_str().unwrap_or("");
            if !nome.starts_with('A') {
                continue;
            }
            linhas.push(json!({
                "quando_utc": agora,
                "alerta": nome.chars().take(2).collect::<String>(),
                "estado": r["state"],
                "ativo_desde": r.get("activeAt").and_then(Value::as_str).unwrap_or(""),
            }));
        }
    }
    for l in &linhas {
        let ativo = l["ativo_desde"].as_str().unwrap_or("");
        println!(
            "{}  {}  {}  desde {}",
            l["quando_utc"].as_str().unwrap_or(""),
            l["alerta"].as_str().unwrap_or(""),
            l["estado"].as_str().unwrap_or(""),
            if ativo.is_empty() { "-" } else { ativo }
        );
    }
    let raiz = raiz_do_repositorio()?;
    let pasta = raiz.join("evidence/e9");
    std::fs::create_dir_all(&pasta).map_err(|e| format!("não criei evidence/e9: {e}"))?;
    let mut acrescimo = String::new();
    for l in &linhas {
        acrescimo.push_str(&l.to_string());
        acrescimo.push('\n');
    }
    use std::io::Write;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(pasta.join("estados.jsonl"))
        .and_then(|mut f| f.write_all(acrescimo.as_bytes()))
        .map_err(|e| format!("não gravei estados.jsonl: {e}"))?;
    Ok(())
}

fn now_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[tokio::main]
async fn main() {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let modo = argumentos
        .first()
        .cloned()
        .unwrap_or_else(|| "--validar".to_string());
    let resultado = async {
        let raiz = raiz_do_repositorio()?;
        let g = Grafana::nova()?;
        match modo.as_str() {
            "--validar" => {
                let saida = argumentos
                    .iter()
                    .position(|a| a == "--saida")
                    .and_then(|i| argumentos.get(i + 1))
                    .map(PathBuf::from)
                    .unwrap_or_else(|| raiz.join("evidence/e9/validacao-alertas.json"));
                validar(&g, &raiz, &saida).await.map(|_| 0)
            }
            "--aplicar" => aplicar(&g, &raiz).await.map(|_| 0),
            "--conferir" => conferir(&g, &raiz).await.map(|e| if e > 0 { 1 } else { 0 }),
            "--estados" => estados(&g).await.map(|_| 0),
            outro => Err(format!("opção desconhecida: {outro}")),
        }
    }
    .await;
    match resultado {
        Ok(codigo) => std::process::exit(codigo),
        Err(erro) => {
            eprintln!("alertas: {erro}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod testes_consulta {
    use super::*;

    #[test]
    fn pontos_falsos_e_indisponiveis_nao_viram_disparos() {
        assert_eq!(instante_verdadeiro(&json!([120, "1"])), Some(120.0));
        for valor in ["0", "NaN", "+Inf", "-Inf", "invalido"] {
            assert_eq!(instante_verdadeiro(&json!([120, valor])), None);
        }
        assert_eq!(instante_verdadeiro(&json!([120])), None);
    }
}
