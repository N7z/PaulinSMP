# PaulinSMP

Servidor de Minecraft com mods para a galera, e o launcher que mantém todo mundo com os mesmos mods.

## O que tem aqui

- `pack/`: o modpack (Minecraft 1.21.1 + Fabric), gerenciado com [packwiz](https://packwiz.infra.link/).
- `datapacks/`: datapacks do servidor (ex: netherite desativada).
- `launcher.json`: o que o launcher lê ao abrir (endereço do pack e do servidor).
- `crates/launcher-core`: lógica do launcher (detecção, sincronização dos mods, perfis).
- `crates/launcher-ui`: interface em Rust + [GPUI](https://gpui.rs).
- `scripts/dev-server.sh`: sobe um servidor local para testes.

## Como o launcher funciona

1. Detecta o Prism Launcher, o Minecraft Launcher oficial ou o SKlauncher (3 e 4).
2. Baixa o `launcher.json` deste repositório e o modpack.
3. Baixa só os mods de cliente que mudaram e confere o hash de cada um.
4. Cria a instância (Prism e SKlauncher 4) ou o perfil (oficial e SKlauncher 3) com Minecraft e Fabric, e adiciona o servidor na lista.
5. Abre o launcher. No Prism já entra direto no servidor, e no SKlauncher 4 já abre o jogo.

## Desenvolvimento

```sh
cargo run -p paulinsmp-launcher
```

No Linux (Fedora) são necessárias as bibliotecas:

```sh
sudo dnf install fontconfig-devel freetype-devel libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libxcb-devel vulkan-loader-devel
```

Para testar com o pack local em vez do GitHub:

```sh
python3 -m http.server 8788 --directory .
PAULINSMP_CONFIG_URL=http://localhost:8788/dev-server/launcher-local.json cargo run -p paulinsmp-launcher
```

### Mexendo no modpack

```sh
cd pack
packwiz modrinth add <mod>
packwiz refresh
```

### Servidor local

```sh
./scripts/dev-server.sh
```
