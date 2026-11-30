// Carga direta na busca, SEM modelo (custo zero). Ferramenta de medição da E7: só roda sob
// demanda, no serviço `tests`, que está na rede interna e enxerga a search-api.
//
//   CARGA_CONCORRENCIA=5 CARGA_REQUISICOES=200 docker compose --profile test run --rm tests \
//     cargo test --locked -p agent carga_direta_busca -- --ignored --nocapture
//
// Mantém exatamente `CARGA_CONCORRENCIA` requisições em voo (JoinSet, sem dependência nova).
// Imprime uma linha `CARGA {json}` por requisição. Não grava nem imprime texto de resposta:
// só status, tempo, quantidade de registros e flag de orçamento.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::isolamento::usuario_do_seed;

// Perfis fixos de filtro, em ordem. Cada requisição i usa o perfil i % 8, e o usuário i % 50.
// Cobrem: amplas (muitos candidatos negados), estreitas, sem resultado e páginas maiores.
const PERFIS: [&str; 8] = [
    "amplo_todos",
    "amplo_aberto",
    "amplo_ganho",
    "estreito_valor",
    "estreito_data",
    "sem_resultado",
    "texto_comum",
    "perdido_amplo",
];

fn corpo_do_perfil(i: usize) -> (&'static str, Value) {
    let nome = PERFIS[i % PERFIS.len()];
    let corpo = match nome {
        "amplo_todos" => json!({"limite": 20}),
        "amplo_aberto" => json!({"filtros": {"status": "open"}, "limite": 100}),
        "amplo_ganho" => json!({"filtros": {"status": "won"}, "limite": 100}),
        "estreito_valor" => {
            json!({"filtros": {"status": "won", "valor_min": "900000", "valor_max": "950000"}, "limite": 20})
        }
        "estreito_data" => {
            json!({"filtros": {"status": "open", "fechamento_de": "2026-03-01", "fechamento_ate": "2026-03-31"}, "limite": 20})
        }
        "sem_resultado" => json!({"filtros": {"texto": "zzqxnaoexiste9"}, "limite": 20}),
        "texto_comum" => json!({"filtros": {"texto": "Consultoria"}, "limite": 20}),
        _ => json!({"filtros": {"status": "lost"}, "limite": 100}),
    };
    (nome, corpo)
}

// Uma requisição. Não guarda nem imprime o texto dos registros.
async fn enviar(
    client: reqwest::Client,
    url: String,
    i: usize,
    usuario: Uuid,
    nivel: usize,
) -> String {
    let (perfil, corpo) = corpo_do_perfil(i);
    // Cabeçalho W3C traceparent com trace e span próprios: a busca abre o span do pedido como
    // filho deste contexto, e o Tempo guarda o trace. Assim cada requisição tem tempos por check
    // e por consulta, por nível, sem depender da exportação de métricas a cada 60 s.
    let trace_id = Uuid::new_v4().simple().to_string();
    let span_id = Uuid::new_v4().simple().to_string()[..16].to_string();
    let traceparent = format!("00-{trace_id}-{span_id}-01");
    let inicio = Instant::now();
    let resposta = client
        .post(format!("{url}/records/search"))
        .header("traceparent", traceparent)
        .header("x-user-id", usuario.to_string())
        .json(&corpo)
        .timeout(Duration::from_secs(60))
        .send()
        .await;
    let latencia = inicio.elapsed().as_secs_f64();
    let (http, registros, interrompido, erro) = match resposta {
        Err(e) if e.is_timeout() => (0, 0, false, "timeout"),
        Err(_) => (0, 0, false, "transporte"),
        Ok(r) => {
            let codigo = r.status().as_u16();
            match r.json::<Value>().await {
                Ok(v) if codigo == 200 => (
                    codigo,
                    v["registros"].as_array().map_or(0, Vec::len),
                    v["interrompido_por_orcamento"].as_bool().unwrap_or(false),
                    "",
                ),
                _ => (codigo, 0, false, "http"),
            }
        }
    };
    json!({"i": i, "nivel": nivel, "perfil": perfil, "trace_id": trace_id, "http": http, "latencia_s": latencia,
           "registros": registros, "interrompido": interrompido, "erro": erro})
    .to_string()
}

#[tokio::test]
#[ignore = "carga de medição da E7: exige search-api e PostgreSQL do Compose (serviço tests)"]
async fn carga_direta_busca() {
    let nivel: usize = std::env::var("CARGA_CONCORRENCIA")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let total: usize = std::env::var("CARGA_REQUISICOES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(200);
    let url = std::env::var("SEARCH_API_URL").expect("SEARCH_API_URL");
    let url_banco = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = PgPool::connect(&url_banco).await.expect("PostgreSQL");

    // 5 equipes x 10 posições: os mesmos 50 usuários sintéticos do driver da E6.
    let mut usuarios = Vec::new();
    for equipe in 1..=5 {
        for posicao in 1..=10 {
            let email = format!("usuario.t{equipe:02}.u{posicao:02}@example.invalid");
            usuarios.push(usuario_do_seed(&pool, &email).await);
        }
    }
    let client = reqwest::Client::new();
    let mut em_voo = JoinSet::new();
    let mut proximo = 0;
    while proximo < total && em_voo.len() < nivel {
        em_voo.spawn(enviar(
            client.clone(),
            url.clone(),
            proximo,
            usuarios[proximo % 50],
            nivel,
        ));
        proximo += 1;
    }
    while let Some(resultado) = em_voo.join_next().await {
        println!("CARGA {}", resultado.expect("tarefa de carga"));
        if proximo < total {
            em_voo.spawn(enviar(
                client.clone(),
                url.clone(),
                proximo,
                usuarios[proximo % 50],
                nivel,
            ));
            proximo += 1;
        }
    }
}
