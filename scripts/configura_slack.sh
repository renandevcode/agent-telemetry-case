#!/usr/bin/env bash
# Configura o destino de aviso (Slack) no Grafana, pela API, a partir de SLACK_WEBHOOK_URL do .env.
# A URL nunca aparece na tela nem em argumentos de processo: vai ao curl pela entrada padrão.
# Pode ser rodado de novo: cria ou atualiza o contato `atlas-slack` e a rota padrão para ele.
#
# Uso: scripts/configura_slack.sh      (com o lgtm no ar)
set -euo pipefail
cd "$(dirname "$0")/.."

url="$(sed -n 's/^SLACK_WEBHOOK_URL=//p' .env | tail -n 1)"
if [ -z "$url" ]; then
    echo "SLACK_WEBHOOK_URL está vazio no .env. Veja docs ou o README (seção Slack)." >&2
    exit 1
fi
porta="$(sed -n 's/^GRAFANA_PORT=//p' .env | tail -n 1)"
base="http://127.0.0.1:${porta:-3000}"
usuario="${GRAFANA_USUARIO:-admin}"
senha="${GRAFANA_SENHA:-admin}"

# Corpo do contato. A URL entra pela entrada padrão do python, não pela linha de comando.
# shellcheck disable=SC2016  # o trecho entre aspas simples é código Python, não shell
contato="$(printf '%s' "$url" | python3 -c '
import json, sys
print(json.dumps({
    "name": "atlas-slack",
    "type": "slack",
    # O Grafana só aceita o webhook em `endpointUrl` dentro de settings: com secureSettings ele
    # rejeita a configuração. Consequência: a URL fica no banco do Grafana, sem cifra extra.
    "settings": {"username": "Atlas Alertas", "endpointUrl": sys.stdin.read()},
}))')"
unset url

codigo="$(printf '%s' "$contato" | curl -s -o /dev/null -w '%{http_code}' -u "$usuario:$senha" \
    -X PUT -H 'Content-Type: application/json' --data-binary @- \
    "$base/api/v1/provisioning/contact-points/atlas-slack")"
if [ "$codigo" = "404" ]; then
    codigo="$(printf '%s' "$contato" | curl -s -o /dev/null -w '%{http_code}' -u "$usuario:$senha" \
        -X POST -H 'Content-Type: application/json' --data-binary @- \
        "$base/api/v1/provisioning/contact-points")"
fi
[ "$codigo" = "200" ] || [ "$codigo" = "201" ] || [ "$codigo" = "202" ] || { echo "contato não gravado (HTTP $codigo)" >&2; exit 1; }
echo "contato atlas-slack gravado (HTTP $codigo)"

# Rota padrão: todo alerta vai para o contato, e o rótulo `dono` entra no agrupamento.
rota='{"receiver":"atlas-slack","group_by":["alertname","dono"]}'
codigo="$(printf '%s' "$rota" | curl -s -o /dev/null -w '%{http_code}' -u "$usuario:$senha" \
    -X PUT -H 'Content-Type: application/json' --data-binary @- \
    "$base/api/v1/provisioning/policies")"
[ "$codigo" = "202" ] || [ "$codigo" = "200" ] || { echo "rota não gravada (HTTP $codigo)" >&2; exit 1; }
echo "rota padrão apontando para atlas-slack (HTTP $codigo)"
