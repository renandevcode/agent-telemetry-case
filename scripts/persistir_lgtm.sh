#!/usr/bin/env bash
# Preserva /data (incluindo o WAL do Loki) e /var/tempo (WAL do live-store).
# O contêiner antigo fica parado após a cópia; `subir.sh` o recria já com o volume.
# Não apaga volume, imagem ou evidência. A cópia passa por um pipe, sem gravar
# segredos do Grafana em temporários nem imprimir seu conteúdo.
set -euo pipefail
cd "$(dirname "$0")/.."
container="$(docker compose ps -a -q lgtm)"
[ -n "$container" ] || exit 0
projeto="$(docker inspect --format '{{index .Config.Labels "com.docker.compose.project"}}' "$container")"
montagens="$(docker inspect --format '{{range .Mounts}}{{println .Destination .Type .Name}}{{end}}' "$container")"
origens=()
volumes=()
for nome in lgtmdata tempodata; do
    case "$nome" in
        lgtmdata) origem=/data ;;
        tempodata) origem=/var/tempo ;;
    esac
    volume="${projeto}_${nome}"
    # Um bind mount ou outro volume no mesmo caminho também precisa ser copiado;
    # só é seguro pular quando o Compose vai reutilizar exatamente o volume atual.
    if grep -Fxq "$origem volume $volume" <<<"$montagens"; then
        continue
    fi
    if docker volume inspect "$volume" >/dev/null 2>&1; then
        echo "O volume $volume já existe, mas o LGTM ainda não o usa. Migração interrompida para preservar os dois conjuntos de dados." >&2
        exit 1
    fi
    origens+=("$origem")
    volumes+=("$volume")
done
[ "${#origens[@]}" -gt 0 ] || exit 0
imagem="$(docker inspect --format '{{.Image}}' "$container")"
estava_rodando="$(docker inspect --format '{{.State.Running}}' "$container")"
echo "Preservando os dados do LGTM antes de configurar persistência."
# O EXIT cobre também falha na criação do volume. O original só é substituído
# pelo Compose depois que a cópia termina com sucesso.
concluiu=0
auxiliar=""
finalizar() {
    local codigo=$?
    if [ -n "$auxiliar" ]; then
        docker rm "$auxiliar" >/dev/null || true
    fi
    if [ "$concluiu" = 0 ] && [ "$estava_rodando" = true ]; then
        docker start "$container" >/dev/null || true
    fi
    return "$codigo"
}
trap finalizar EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
docker stop --time 30 "$container" >/dev/null
# Não depende de tar dentro da imagem LGTM. O daemon extrai no volume de um
# contêiner que nunca inicia; -a conserva UID/GID dos arquivos originais.
for indice in "${!origens[@]}"; do
    origem="${origens[$indice]}"
    volume="${volumes[$indice]}"
    docker volume create "$volume" >/dev/null
    auxiliar="$(docker create --network none --user 0 \
        --mount "type=volume,source=$volume,target=/destino" "$imagem")"
    if ! docker cp -a "$container:$origem/." - | docker cp -a - "$auxiliar:/destino"; then
        echo "Falha ao preservar $origem; subida interrompida. Volumes e original preservados para inspeção. Se estava rodando, o original será religado." >&2
        exit 1
    fi
    docker rm "$auxiliar" >/dev/null
    auxiliar=""
done
concluiu=1
echo "Dados e WAL preservados. O original continua parado até a subida com o novo Compose."
