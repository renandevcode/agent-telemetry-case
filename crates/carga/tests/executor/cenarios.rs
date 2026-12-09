// Compilados no binário: exercitam o mesmo executor e os mesmos arquivos, sem Docker.
use super::*;
use axum::{Json, Router, routing::post};
use std::sync::atomic::{AtomicUsize, Ordering};

fn pedido(ordem: u64) -> Pedido {
    Pedido {
        ordem,
        tipo: "simulado".into(),
        equipe: 1,
        uid: "MARCA-USUARIO".into(),
        pergunta: "MARCA-PERGUNTA".into(),
    }
}

fn opcoes(agente: String, concorrencia: usize) -> Opcoes {
    Opcoes {
        conjunto: "piloto".into(),
        concorrencia,
        saida: std::env::temp_dir().join(format!("atlas-executor-{}", uuid::Uuid::new_v4())),
        agente,
    }
}

fn raiz() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn registros(opcoes: &Opcoes) -> Vec<Value> {
    std::fs::read_to_string(opcoes.saida.join("tarefas.jsonl"))
        .expect("JSONL")
        .lines()
        .map(|linha| serde_json::from_str(linha).expect("registro válido"))
        .collect()
}

async fn servidor(app: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("porta local");
    let url = format!("http://{}", listener.local_addr().expect("endereço"));
    let tarefa =
        tokio::spawn(async move { axum::serve(listener, app).await.expect("servidor local") });
    (url, tarefa)
}

#[tokio::test]
async fn concorrencia_limitada_separa_fila_de_http_e_uso_parcial() {
    for concorrencia in [1, 2, 5] {
        let quantidade = 2 * concorrencia;
        let ativos = Arc::new(AtomicUsize::new(0));
        let pico = Arc::new(AtomicUsize::new(0));
        let barreira = Arc::new(tokio::sync::Barrier::new(concorrencia));
        let app = Router::new().route("/tasks", post({
        let ativos = ativos.clone(); let pico = pico.clone();
        move |Json(corpo): Json<Value>| {
            let ativos = ativos.clone(); let pico = pico.clone(); let barreira = barreira.clone();
            async move {
                let n = ativos.fetch_add(1, Ordering::SeqCst) + 1;
                pico.fetch_max(n, Ordering::SeqCst);
                barreira.wait().await;
                tokio::time::sleep(Duration::from_millis(60)).await;
                ativos.fetch_sub(1, Ordering::SeqCst);
                if corpo["question"] == "parcial" {
                    (axum::http::StatusCode::SERVICE_UNAVAILABLE, Json(json!({
                        "status": "falha_dependencia", "uso": {"tokens_entrada": 10, "tokens_saida": null, "custo": 0.0}
                    })))
                } else {
                    (axum::http::StatusCode::OK, Json(json!({"status": "ok", "uso": {
                        "tokens_entrada": 10, "tokens_saida": 2, "tokens_cache": 3, "tokens_raciocinio": 1, "custo": 0.01
                    }})))
                }
            }
        }
    }));
        let (url, servidor) = servidor(app).await;
        let opcoes = opcoes(url, concorrencia);
        let manifesto = manifesto_do_executor(&opcoes, &raiz()).expect("manifesto");
        let arquivos = reservar_saida(&opcoes.saida).expect("reserva");
        let mut pedidos: Vec<_> = (0..quantidade as u64).map(pedido).collect();
        pedidos[quantidade - 1].pergunta = "parcial".into();
        let resumo = tokio::time::timeout(
            Duration::from_secs(5),
            executar_pedidos(
                &opcoes,
                pedidos,
                cliente_http(TEMPO_LIMITE).expect("cliente"),
                manifesto,
                arquivos,
            ),
        )
        .await
        .expect("executor não pode travar")
        .expect("rodada");
        servidor.abort();
        assert_eq!(
            pico.load(Ordering::SeqCst),
            concorrencia,
            "atinge a concorrência configurada, sem excedê-la"
        );
        assert_eq!(resumo["sucessos_confirmados"], quantidade - 1);
        assert_eq!(resumo["falhas_confirmadas_servidor"], 1);
        assert_eq!(resumo["resultados_desconhecidos"], 0);
        assert_eq!(
            resumo["cobertura_uso"]["tokens_saida"]["tarefas_com_dado"],
            quantidade - 1
        );
        assert!(resumo["cobertura_uso"]["tokens_saida"]["total_completo"].is_null());
        assert_eq!(
            resumo["cobertura_uso"]["tokens_totais"]["soma_conhecida"],
            (quantidade - 1) * 12
        );
        assert_eq!(
            resumo["cobertura_uso"]["custo"]["tarefas_com_dado"], quantidade,
            "zero informado é conhecido"
        );
        let registros = registros(&opcoes);
        assert_eq!(registros.len(), quantidade);
        assert_eq!(
            registros
                .iter()
                .filter(|r| r["espera_vaga_s"].as_f64().expect("espera") >= 0.04)
                .count(),
            concorrencia
        );
        for r in &registros {
            let inicio = r["inicio_envio_desde_inicio_run_s"]
                .as_f64()
                .expect("inicio");
            let criacao = r["criacao_desde_inicio_run_s"].as_f64().expect("criação");
            let fim = r["fim_desde_inicio_run_s"].as_f64().expect("fim");
            let http = r["duracao_http_s"].as_f64().expect("http");
            let total = r["duracao_total_s"].as_f64().expect("total");
            assert!(criacao <= inicio && inicio <= fim);
            assert!((fim - inicio - http).abs() < 1e-9);
            assert!((fim - criacao - total).abs() < 1e-9);
            assert!(total >= http + r["espera_vaga_s"].as_f64().expect("fila"));
            assert_eq!(r["duracao_cliente_s"], r["duracao_http_s"]);
            assert_eq!(r["inicio_utc"], r["inicio_envio_utc"]);
            assert!(!r.to_string().contains("MARCA-"));
        }
        std::fs::remove_dir_all(&opcoes.saida).expect("remover apenas fixture temporária");
    }
}

#[tokio::test]
async fn manifesto_precede_envios_e_jsonl_preserva_conclusoes_antes_do_fim() {
    let liberar = Arc::new(tokio::sync::Notify::new());
    let mut opcoes = opcoes("http://127.0.0.1:9".into(), 2);
    let app =
        Router::new().route(
            "/tasks",
            post({
                let liberar = liberar.clone();
                let pasta = opcoes.saida.clone();
                move |headers: axum::http::HeaderMap, Json(corpo): Json<Value>| {
                    let liberar = liberar.clone();
                    let pasta = pasta.clone();
                    async move {
                        let manifesto: Value = serde_json::from_slice(
                            &std::fs::read(pasta.join("manifesto.json"))
                                .expect("manifesto deve preceder a rede"),
                        )
                        .expect("manifesto válido antes do pedido");
                        let pedidos = manifesto["pedidos"].as_array().expect("planejamento");
                        assert!(
                            pedidos.iter().any(|p| p["request_id"]
                                == headers["x-request-id"].to_str().expect("id"))
                        );
                        if corpo["question"] == "lenta" {
                            liberar.notified().await;
                        }
                        Json(json!({"status": "ok"}))
                    }
                }
            }),
        );
    let (url, servidor) = servidor(app).await;
    opcoes.agente = url;
    let manifesto = manifesto_do_executor(&opcoes, &raiz()).expect("manifesto");
    let arquivos = reservar_saida(&opcoes.saida).expect("reserva");
    let mut lenta = pedido(0);
    lenta.pergunta = "lenta".into();
    let observar = async {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if registros(&opcoes).len() == 1 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("primeira conclusão deve estar gravada");
        let manifesto: Value = serde_json::from_slice(
            &std::fs::read(opcoes.saida.join("manifesto.json")).expect("arquivo manifesto"),
        )
        .expect("manifesto válido");
        assert_eq!(manifesto["pedidos"].as_array().expect("pedidos").len(), 2);
        assert!(
            std::fs::read(opcoes.saida.join("resumo.json"))
                .expect("resumo reservado")
                .is_empty()
        );
        assert_eq!(
            registros(&opcoes)[0]["ordem"],
            1,
            "grava por conclusão, não espera ordem de criação"
        );
        liberar.notify_one();
    };
    let (resumo, ()) = tokio::join!(
        executar_pedidos(
            &opcoes,
            vec![lenta, pedido(1)],
            cliente_http(TEMPO_LIMITE).expect("cliente"),
            manifesto,
            arquivos
        ),
        observar
    );
    assert_eq!(resumo.expect("resumo")["tarefas"], 2);
    assert_eq!(registros(&opcoes).len(), 2);
    servidor.abort();
    std::fs::remove_dir_all(&opcoes.saida).expect("fixture temporária");
}

#[tokio::test]
async fn resposta_perdida_apos_recebimento_fica_desconhecida_com_id_reconciliavel() {
    use std::io::Read;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("porta local");
    let url = format!("http://{}", listener.local_addr().expect("endereço"));
    let servidor = std::thread::spawn(move || {
        let (mut conexao, _) = listener.accept().expect("receber pedido");
        conexao
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout local");
        let mut recebido = Vec::new();
        let mut buffer = [0; 2048];
        loop {
            let lidos = conexao.read(&mut buffer).expect("ler pedido");
            assert_ne!(lidos, 0);
            recebido.extend_from_slice(&buffer[..lidos]);
            if recebido.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let cabecalho = String::from_utf8_lossy(&recebido);
        let id = cabecalho
            .lines()
            .find_map(|linha| {
                linha
                    .split_once(':')
                    .filter(|(nome, _)| nome.eq_ignore_ascii_case("x-request-id"))
                    .map(|(_, v)| v.trim().to_string())
            })
            .expect("request id recebido");
        // O servidor recebeu o pedido e perde a conexão sem dizer o resultado.
        drop(conexao);
        id
    });
    let opcoes = opcoes(url, 1);
    let manifesto = manifesto_do_executor(&opcoes, &raiz()).expect("manifesto");
    let arquivos = reservar_saida(&opcoes.saida).expect("reserva");
    let resumo = executar_pedidos(
        &opcoes,
        vec![pedido(0)],
        cliente_http(Duration::from_secs(5)).expect("cliente"),
        manifesto,
        arquivos,
    )
    .await
    .expect("rodada");
    let id_recebido = servidor.join().expect("servidor local");
    let registros = registros(&opcoes);
    assert_eq!(registros[0]["request_id"], id_recebido);
    assert_eq!(
        registros[0]["classificacao_resultado"],
        "resultado_desconhecido"
    );
    assert_eq!(registros[0]["pendente_reconciliacao"], true);
    assert_eq!(resumo["resultados_desconhecidos"], 1);
    assert_eq!(resumo["falhas_confirmadas_servidor"], 0);
    assert!(resumo["cobertura_uso"]["custo"]["soma_conhecida"].is_null());
    let manifesto: Value = serde_json::from_slice(
        &std::fs::read(opcoes.saida.join("manifesto.json")).expect("manifesto"),
    )
    .expect("JSON");
    assert_eq!(manifesto["pedidos"][0]["request_id"], id_recebido);
    std::fs::remove_dir_all(&opcoes.saida).expect("fixture temporária");
}

#[test]
fn cobertura_preserva_null_zero_e_registros_antigos() {
    let resumo = resumir_uso(&[
        json!({"uso": {"tokens_entrada": 4, "tokens_saida": 2, "custo": 0}}),
        json!({"uso": {"tokens_entrada": 8}}),
        json!({}),
    ]);
    assert_eq!(resumo["tokens_entrada"]["soma_conhecida"], 12);
    assert_eq!(resumo["tokens_entrada"]["tarefas_sem_dado"], 1);
    assert_eq!(resumo["tokens_totais"]["soma_conhecida"], 6);
    assert_eq!(resumo["custo"]["soma_conhecida"], 0.0);
    assert_eq!(resumo["custo"]["tarefas_com_dado"], 1);
    assert!(resumo["custo"]["total_completo"].is_null());
    assert!(resumo["tokens_cache"]["soma_conhecida"].is_null());
    let vazio = resumir_uso(&[]);
    assert!(vazio["custo"]["cobertura"].is_null());
    assert!(vazio["custo"]["total_completo"].is_null());
}

#[test]
fn manifesto_nao_expoe_segredos_nem_inventa_configuracao_do_servidor() {
    let mut opcoes = opcoes("http://127.0.0.1:8080/prefixo-privado".into(), 5);
    let manifesto = manifesto_do_executor(&opcoes, &raiz()).expect("manifesto");
    assert!(!manifesto.to_string().contains("prefixo-privado"));
    assert_eq!(manifesto["configuracao_servidor_verificada"], false);
    for url in [
        "http://usuario:MARCA-SEGREDO@localhost",
        "http://localhost?token=MARCA-SEGREDO",
        "http://localhost#MARCA-SEGREDO",
    ] {
        opcoes.agente = url.into();
        let erro = manifesto_do_executor(&opcoes, &raiz()).expect_err("recusar URL secreta");
        assert!(!erro.contains("MARCA-"));
    }
}
