#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SERVER="$ROOT/dev-server"
PACK="$ROOT/pack"
UA="Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:144.0) Gecko/20100101 Firefox/144.0"
MC_VERSION="$(grep '^minecraft' "$PACK/pack.toml" | cut -d'"' -f2)"
FABRIC_VERSION="$(grep '^fabric' "$PACK/pack.toml" | cut -d'"' -f2)"
FABRIC_INSTALLER="1.1.2"
PACK_PORT=8787
MEMORY="${MEMORY:-4G}"

download() {
    curl -fsSL -A "$UA" -o "$2" "$1"
}

setup_java() {
    if [[ -x "$SERVER/java/bin/java" ]]; then
        return
    fi
    echo "Baixando Java 21..."
    mkdir -p "$SERVER/java"
    download "https://api.adoptium.net/v3/binary/latest/21/ga/linux/x64/jre/hotspot/normal/eclipse" "$SERVER/java.tar.gz"
    tar -xzf "$SERVER/java.tar.gz" -C "$SERVER/java" --strip-components=1
    rm "$SERVER/java.tar.gz"
}

setup_fabric() {
    if [[ -f "$SERVER/fabric-server.jar" ]]; then
        return
    fi
    echo "Baixando servidor Fabric $FABRIC_VERSION para Minecraft $MC_VERSION..."
    download "https://meta.fabricmc.net/v2/versions/loader/$MC_VERSION/$FABRIC_VERSION/$FABRIC_INSTALLER/server/jar" "$SERVER/fabric-server.jar"
}

sync_mods() {
    echo "Sincronizando mods do pack (lado servidor)..."
    if [[ ! -f "$SERVER/packwiz-installer-bootstrap.jar" ]]; then
        download "https://github.com/packwiz/packwiz-installer-bootstrap/releases/latest/download/packwiz-installer-bootstrap.jar" "$SERVER/packwiz-installer-bootstrap.jar"
    fi
    (cd "$PACK" && packwiz refresh >/dev/null && packwiz serve --port "$PACK_PORT" >/dev/null 2>&1) &
    local serve_pid=$!
    trap 'kill $serve_pid 2>/dev/null || true' RETURN
    for _ in $(seq 1 30); do
        curl -fs "http://localhost:$PACK_PORT/pack.toml" >/dev/null && break
        sleep 0.5
    done
    (cd "$SERVER" && "$SERVER/java/bin/java" -jar packwiz-installer-bootstrap.jar -g -s server "http://localhost:$PACK_PORT/pack.toml")
}

setup_config() {
    echo "eula=true" > "$SERVER/eula.txt"
    if [[ ! -f "$SERVER/server.properties" ]]; then
        cat > "$SERVER/server.properties" <<EOF
motd=PaulinSMP (teste local)
online-mode=false
enforce-secure-profile=false
difficulty=normal
spawn-protection=0
view-distance=10
simulation-distance=8
max-players=10
EOF
    fi
    mkdir -p "$SERVER/world/datapacks"
    rm -rf "$SERVER/world/datapacks/sem-netherite"
    cp -r "$ROOT/datapacks/sem-netherite" "$SERVER/world/datapacks/"
}

apply_server_files() {
    echo "Aplicando configs do servidor (server/)..."
    cp -r "$ROOT/server/." "$SERVER/"
}

start() {
    echo "Iniciando servidor (porta 25565, ${MEMORY} de RAM)..."
    cd "$SERVER"
    exec "$SERVER/java/bin/java" -Xms1G -Xmx"$MEMORY" -jar fabric-server.jar nogui
}

mkdir -p "$SERVER"
setup_java
setup_fabric
sync_mods
setup_config
apply_server_files

if [[ "${1:-}" != "--setup-only" ]]; then
    start
fi
