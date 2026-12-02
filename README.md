## Stremio Fork (este fork)

App de Windows do [fork do stremio-web](https://github.com/batatinhafcbatatinha-pixel/stremio-web), em Rust (WebView2 + mpv).

- **Interface do fork embutida:** a pasta `web/` ao lado do `.exe` é servida em `http://127.0.0.1:11480/` (porta fixa, para o login e os ajustes ficarem guardados). Sem a pasta, o app abre a interface oficial, como antes.
- **Anime4K:** os shaders oficiais (`shaders/anime4k`) rodam no mpv. O modo (A, B, C e as versões rápidas) é escolhido em Configurações › Aparelho. A interface só manda o nome do modo; a lista de arquivos fica fixa no app.
- **Convive com o Stremio oficial:** pipe de instância única próprio, outro AppId no instalador e o atualizador oficial desligado (ele trocaria o fork pelo app oficial).

- **Janela pequena:** mínimo de 400×260 (abre em 1000×600 na primeira vez).
- **Servidor de streaming pela mesma origem:** o servidor da interface repassa ao servidor de streaming tudo que não é arquivo da interface, porque o servidor oficial só libera CORS para as origens da Stremio.

### Instalar

Baixe o `StremioFork-portable.zip` em [Releases](https://github.com/batatinhafcbatatinha-pixel/stremio-shell-ng/releases), extraia e abra `stremio-shell-ng.exe` (precisa do WebView2, que já vem no Windows 10 e 11). Outras plataformas: veja o [README do stremio-web do fork](https://github.com/batatinhafcbatatinha-pixel/stremio-web#instalar).

### Montar

```powershell
# no stremio-web: pnpm run build
cargo build --release
.\scripts\fork-assets.ps1 -Package   # web/, shaders/ e dist\StremioFork-portable.zip
```

O instalador (`setup\Stremio.iss`, Inno Setup 6) já inclui `web/` e `shaders/`.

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
