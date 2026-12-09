#!/usr/bin/env bash
# Sobe o ambiente inteiro na ordem do README, em um comando. Não apaga volumes.
# Pode ser rodado de novo: o seed reaproveita a store e o modelo do OpenFGA (ver crates/seed).
#
# Uso: scripts/subir.sh
# Prepara o .env automaticamente. O script nunca imprime valores de segredo.
set -euo pipefail
SECONDS=0

# Vai para a raiz do repositório, para o compose achar o compose.yaml e o .env.
cd "$(dirname "$0")/.."

for comando in curl docker; do
    if ! command -v "$comando" >/dev/null; then
        echo "Falta instalar $comando (veja o README)." >&2
        exit 1
    fi
done
bash scripts/configurar.sh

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
        # Também funciona quando a última linha existente não termina em newline.
        printf '\n%s=%s\n' "$chave" "$valor" >> .env
    fi
}

echo "1/6 Baixando imagens"
docker compose pull --ignore-buildable

echo "2/6 Construindo a aplicação"
docker compose build agent

echo "3/6 Subindo banco, OpenFGA e observabilidade"
bash scripts/persistir_lgtm.sh
docker compose up -d --wait --wait-timeout 180 postgres openfga lgtm

echo "4/6 Carregando o CRM e as permissões"
# A saída do seed traz as linhas OPENFGA_STORE_ID=... e OPENFGA_MODEL_ID=...
saida_seed="$(docker compose --profile seed run --rm --no-deps seed load)"
store="$(printf '%s\n' "$saida_seed" | sed -n 's/^OPENFGA_STORE_ID=//p' | tail -n 1)"
modelo="$(printf '%s\n' "$saida_seed" | sed -n 's/^OPENFGA_MODEL_ID=//p' | tail -n 1)"
if [[ ! "$store" =~ ^[0-9A-HJKMNP-TV-Z]{26}$ ]] || [[ ! "$modelo" =~ ^[0-9A-HJKMNP-TV-Z]{26}$ ]]; then
    echo "O seed não retornou IDs válidos para OPENFGA_STORE_ID e OPENFGA_MODEL_ID. Confira os logs do serviço seed." >&2
    exit 1
fi
grava_no_env OPENFGA_STORE_ID "$store"
grava_no_env OPENFGA_MODEL_ID "$modelo"
# O ambiente do shell prevalece sobre .env no Compose. O par retornado pelo seed
# precisa valer também quando havia IDs antigos exportados no terminal.
export OPENFGA_STORE_ID="$store" OPENFGA_MODEL_ID="$modelo"
echo "IDs do OpenFGA gravados no .env."
docker compose --profile seed run --rm --no-deps seed verify

echo "5/6 Subindo a busca e o agente"
# O seed pode ter encontrado outra store após restaurar/trocar o banco: o Compose
# recria a busca com os IDs recém-gravados e espera a prontidão real das dependências.
docker compose up -d --no-deps --no-build --wait --wait-timeout 180 search-api
docker compose up -d --no-deps --no-build --wait --wait-timeout 180 agent

echo "6/6 Esperando o agente ficar pronto"
porta="${AGENT_PORT:-$(valor_do_env AGENT_PORT)}"
porta="${porta:-8080}"
for _ in $(seq 1 60); do
    if curl -fsS --max-time 6 "http://127.0.0.1:${porta}/ready" >/dev/null 2>&1; then
        echo "Pronto."
        echo "Agente:  http://127.0.0.1:${porta}"
        porta_grafana="${GRAFANA_PORT:-$(valor_do_env GRAFANA_PORT)}"
        echo "Grafana: http://127.0.0.1:${porta_grafana:-3000}"
        echo "Tempo total da subida: ${SECONDS} s (pull, build, migrações, seed e prontidão)."
        exit 0
    fi
    sleep 2
done

echo "O agente não respondeu em /ready após 120 s. Veja: docker compose logs --tail=50 agent search-api" >&2
exit 1
