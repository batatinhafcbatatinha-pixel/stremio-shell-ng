## Stremio Fork (este fork)

App de PC do [fork do stremio-web](https://github.com/batatinhafcbatatinha-pixel/stremio-web), em Rust: Windows (WebView2 + mpv, na raiz), Linux (WebKitGTK + mpv, em [`linux/`](#linux)) e macOS (WKWebView + mpv, em [`macos/`](#macos)).

- **Interface do fork embutida:** a pasta `web/` ao lado do `.exe` é servida em `http://127.0.0.1:11480/` (porta fixa, para o login e os ajustes ficarem guardados). Sem a pasta, o app abre a interface oficial, como antes.
- **Anime4K:** os shaders oficiais (`shaders/anime4k`) rodam no mpv. O modo (A, B, C e as versões rápidas) é escolhido em Configurações › Aparelho. A interface só manda o nome do modo; a lista de arquivos fica fixa no app.
- **Convive com o Stremio oficial:** pipe de instância única próprio, outro AppId no instalador e o atualizador oficial desligado (ele trocaria o fork pelo app oficial).

- **Janela pequena:** mínimo de 400×260 (abre em 1000×600 na primeira vez).
- **Picture-in-picture:** a interface pede `win-set-pip` e a janela vira um player de 480×270 (na escala da tela), sempre visível, no canto inferior direito da tela onde está; ao sair, volta ao tamanho, posição, maximizada e "sempre visível" de antes. A interface fica sabendo por `win-pip-changed` (e o handshake anuncia `pictureInPicture`). Entrar em tela cheia sai do picture-in-picture.
- **Miniplayer:** a interface põe o vídeo do mpv num quadro no canto (`video-margin-ratio-*`) e abre um buraco nesse lugar da página.
- **Servidor de streaming pela mesma origem:** o servidor da interface repassa ao servidor de streaming tudo que não é arquivo da interface, porque o servidor oficial só libera CORS para as origens da Stremio.

### Instalar

Baixe o `StremioFork-portable.zip` em [Releases](https://github.com/batatinhafcbatatinha-pixel/stremio-shell-ng/releases), extraia e abra `stremio-shell-ng.exe` (precisa do WebView2, que já vem no Windows 10 e 11). Linux e macOS: [abaixo](#linux). Outras plataformas: veja o [README do stremio-web do fork](https://github.com/batatinhafcbatatinha-pixel/stremio-web#instalar).

### Montar

```powershell
# no stremio-web: pnpm run build
cargo build --release
.\scripts\fork-assets.ps1 -Package   # web/, shaders/ e dist\StremioFork-portable.zip
```

**Release:** em Actions › Release › Run workflow (com a tag, ou vazio para `v<versão>-fork.<n>`). Ele monta Windows, Linux e macOS e publica os três num release só; se nenhum Mac do GitHub pegar o build do macOS, o release sai sem ele. Os builds de push e pull request não guardam artefatos.

O instalador (`setup\Stremio.iss`, Inno Setup 6) já inclui `web/` e `shaders/`.

### Linux

O app de Linux (`linux/`) mostra a mesma interface do fork, transparente, sobre o mpv (a render API do libmpv desenha numa `GtkGLArea` por baixo do WebKitGTK). O protocolo do player é o mesmo do app de Windows, traduzido pelo núcleo em Rust que os apps de celular também usam ([stremio-mobile/core](https://github.com/batatinhafcbatatinha-pixel/stremio-mobile/tree/main/core)); a interface não percebe a diferença.

- **Servidor de streaming junto:** o pacote traz o Node oficial e o `server.js` da Stremio (conferidos por SHA-256 na montagem). O app o inicia sozinho, a menos que já haja um na porta 11470 (Stremio aberto, Docker); ao fechar o app, o servidor fecha junto, mesmo se o app for morto.
- **Links magnet e `stremio://`:** `stremio-fork magnet:?…` (ou clicar num magnet no navegador, pelo atalho do menu) abre o link; com o app já aberto, vai para a mesma janela.
- **Miniplayer e picture-in-picture:** como no Windows. No picture-in-picture a janela vira um player de 480×270, sempre visível, no canto inferior direito da tela, e volta ao tamanho e lugar de antes (no X11; no Wayland quem decide onde a janela fica é o compositor).
- **Instalar:** baixe `stremio-fork-linux-x86_64.tar.gz` em [Releases](https://github.com/batatinhafcbatatinha-pixel/stremio-shell-ng/releases), extraia e rode `./install.sh` (copia para `~/.local` e cria o atalho no menu). Precisa do WebKitGTK 4.1 e do libmpv do sistema:
  - Ubuntu/Debian: `sudo apt install libwebkit2gtk-4.1-0 libmpv2`
  - Fedora: `sudo dnf install webkit2gtk4.1 mpv-libs`
  - Arch: `sudo pacman -S webkit2gtk-4.1 mpv`
- **Montar:** com as bibliotecas `-dev` (no Ubuntu, `libgtk-3-dev libwebkit2gtk-4.1-dev libmpv-dev`) e o Rust: `WEB=<stremio-web>/build sh linux/package.sh` gera `linux/dist/`. Para desenvolver: `cargo run` em `linux/` com `STREMIO_FORK_WEB=<stremio-web>/build`; `STREMIO_FORK_DEVTOOLS=1` liga o inspetor e mostra o console da página na saída.

Testado no Ubuntu 24.04 (WSL): interface, magnet, reprodução de torrent pelo mpv e encerramento. Ainda não testado numa distribuição com placa de vídeo de verdade (no WSL o OpenGL é por software).

### macOS

O app de macOS (`macos/`) é o mesmo arranjo, em Swift: a interface do fork num WKWebView transparente sobre o mpv ([MPVKit](https://github.com/mpvkit/MPVKit), pela render API em OpenGL, como o IINA), com o mesmo núcleo em Rust do app de Linux (o mesmo commit). Universal (Apple Silicon e Intel), macOS 12 ou mais novo.

- **Servidor de streaming dentro do app:** o Node.js e o `server.js` oficial vão em `Contents/Resources/server`; se o Stremio já estiver aberto, o app usa o servidor dele.
- **Miniplayer e picture-in-picture:** como no Windows e no Linux. No picture-in-picture a janela vira um player de 480×270 que flutua sobre as outras (e em todas as mesas), no canto inferior direito da tela, e volta como estava. Tela cheia é a do macOS.
- **Links:** o app abre `stremio://` e `magnet:`.
- **Instalar:** baixe `stremio-fork-macos.zip` em [Releases](https://github.com/batatinhafcbatatinha-pixel/stremio-shell-ng/releases), extraia e arraste o `Stremio Fork.app` para Aplicativos. O app não é assinado pela Apple: na primeira vez, clique com o botão direito › Abrir (ou rode `xattr -dr com.apple.quarantine "/Applications/Stremio Fork.app"`).
- **Montar:** com o Xcode, o `xcodegen` e o Rust com os alvos `aarch64-apple-darwin` e `x86_64-apple-darwin`: `WEB=<stremio-web>/build sh macos/package.sh` gera `macos/dist/`. Para desenvolver, abra o `StremioFork.xcodeproj` que ele cria; `STREMIO_FORK_WEB` troca a interface e `STREMIO_FORK_DEVTOOLS=1` liga o inspetor do Safari e o log do mpv; `STREMIO_FORK_NO_VIDEO=1` abre sem o mpv.
- **Ainda não testado num Mac de verdade:** o CI monta o app e o abre num Mac virtual (interface, proxy e servidor de streaming respondem), mas a reprodução de vídeo não foi conferida.

## Stremio shell: new gen

A Windows-only shell using WebView2 and MPV

Goals:
* Performance
* Reliability
* Easy to ship

In all three, this architecture excels the [Qt-based shell](https://github.com/Stremio/stremio-shell): it is about 2-5x more efficient depending on the use case, as it allows MPV to render directly in the window through it's optimal video output rather than using libmpv to integrate with Qt.

This is due to Qt having a complex rendering pipeline involving ANGLE and multiple levels of composing and drawing to textures, which inhibits full HW acceleration.

Meanwhile in this setup MPV uses whichever pipeline it considers to be optimal (like the mpv desktop app), which is normally d3d11, allowing full HW acceleration.

For web rendering, we use the native WebView2, which is Chromium based but shipped as a part of Windows 10: therefore we do not need to ship our own "distribution" of Chromium.

Finally, this should be a lot more reliable as it uses a much simpler and more native overall architecture.

## Native ASS subtitles

The WebUI handshake advertises `nativeAssSubtitles=true` after the existing GPU
capability. The player accepts these subtitle commands:

```json
["mpv-command", ["sub-add", "https://example.com/subtitles.ass", "auto", "English", "eng"]]
["mpv-command", ["sub-remove", "7"]]
```

Subtitle loading runs on a dedicated mpv client with one asynchronous command in
flight. `loadfile` and `stop` cancel and drain subtitle work before changing media.
Subtitle commands do not reset video readiness. The WebUI matches `track-list`
titles to the current request before setting `sid`, preventing late loads from
changing the user's selection.

mpv handles fonts embedded in the media or subtitle file and installed system
fonts. Subtitles with separate font URLs stay in the WebUI libass renderer.
