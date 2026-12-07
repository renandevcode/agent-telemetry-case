#!/usr/bin/env bash
# Sobe o ambiente inteiro na ordem do README, em um comando. Não apaga volumes.
# Pode ser rodado de novo: o seed reaproveita a store e o modelo do OpenFGA (ver crates/seed).
#
# Uso: scripts/subir.sh
# Pré-requisito: .env preenchido (ver .env.example). O script nunca imprime valores de segredo.
set -euo pipefail

# Vai para a raiz do repositório, para o compose achar o compose.yaml e o .env.
cd "$(dirname "$0")/.."

if [ ! -f .env ]; then
    echo "Falta o arquivo .env. Rode: cp .env.example .env, e preencha os valores (README, seção Instalação)." >&2
    exit 1
fi

# Lê o valor de uma variável do .env sem executar o arquivo.
valor_do_env() {
    sed -n "s/^$1=//p" .env | tail -n 1
}

# Grava ou troca uma variável no .env. Só usado para os IDs do OpenFGA, que não são segredos.
grava_no_env() {
    local chave="$1" valor="$2"
    if grep -q "^${chave}=" .env; then
        sed -i "s|^${chave}=.*|${chave}=${valor}|" .env
    else
        printf '%s=%s\n' "$chave" "$valor" >> .env
    fi
}

echo "1/6 Baixando imagens"
docker compose pull --ignore-buildable

echo "2/6 Construindo a aplicação"
docker compose build

echo "3/6 Subindo banco, OpenFGA e observabilidade"
docker compose up -d postgres openfga lgtm

echo "4/6 Carregando o CRM e as permissões"
# A saída do seed traz as linhas OPENFGA_STORE_ID=... e OPENFGA_MODEL_ID=...
saida_seed="$(docker compose --profile seed run --rm seed load)"
store="$(printf '%s\n' "$saida_seed" | sed -n 's/^OPENFGA_STORE_ID=//p' | tail -n 1)"
modelo="$(printf '%s\n' "$saida_seed" | sed -n 's/^OPENFGA_MODEL_ID=//p' | tail -n 1)"
if [ -z "$store" ] || [ -z "$modelo" ]; then
    echo "O seed não imprimiu OPENFGA_STORE_ID e OPENFGA_MODEL_ID. Veja a saída acima." >&2
    exit 1
fi
grava_no_env OPENFGA_STORE_ID "$store"
grava_no_env OPENFGA_MODEL_ID "$modelo"
echo "IDs do OpenFGA gravados no .env."

echo "5/6 Subindo a busca e o agente"
# --no-deps: não recria o lgtm (ele não tem volume; recriar perde traces e métricas).
docker compose up -d --no-deps search-api agent

echo "6/6 Esperando o agente ficar pronto"
porta="$(valor_do_env AGENT_PORT)"
porta="${porta:-8080}"
for _ in $(seq 1 60); do
    if curl -fsS "http://127.0.0.1:${porta}/ready" >/dev/null 2>&1; then
        echo "Pronto."
        echo "Agente:  http://127.0.0.1:${porta}"
        porta_grafana="$(valor_do_env GRAFANA_PORT)"
        echo "Grafana: http://127.0.0.1:${porta_grafana:-3000}"
        exit 0
    fi
    sleep 2
done

echo "O agente não respondeu em /ready após 120 s. Veja: docker compose logs --tail=50 agent search-api" >&2
exit 1
