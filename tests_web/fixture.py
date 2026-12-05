"""Serve shipped assets at a nested ingress path for browser tests only."""

import json
import subprocess
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

WEB_ROOT = Path(__file__).resolve().parents[1] / "web"
INGRESS = "/api/hassio_ingress/browser-test/"
PANEL = "/app/f1c71000_downloads"
SIDEBAR = "/f1c71000_downloads"
PANEL_HTML = f"""<!doctype html>
<iframe title="Downloads" src="{INGRESS}"></iframe>
<script>
const frame = document.querySelector("iframe");
function properties() {{
  frame.contentWindow.postMessage({{
    type: "home-assistant/properties",
    route: {{prefix: "{PANEL}", path: location.pathname.slice("{PANEL}".length) || "/"}}
  }}, location.origin);
}}
addEventListener("message", event => {{
  if (event.source !== frame.contentWindow || event.origin !== location.origin) return;
  const {{type, path, options}} = event.data;
  if (type === "home-assistant/navigate") {{
    const previous = history.state || {{}};
    history[options.replace ? "replaceState" : "pushState"]({{...previous, ...options.data}}, "", path);
  }}
  if (type === "home-assistant/navigate" || type === "home-assistant/subscribe-properties") properties();
}});
addEventListener("popstate", properties);
</script>""".encode()



def ui_root() -> Path:
    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked"],
            cwd=WEB_ROOT.parent,
            text=True,
        )
    )
    for package in metadata["packages"]:
        if package["name"] == "ha-app-ui":
            return Path(package["manifest_path"]).parent
    raise RuntimeError("The locked shared UI dependency is unavailable")


UI_ROOT = ui_root()

ASSETS = {
    "": ("index.html", "text/html; charset=utf-8"),
    "style.css": ("style.css", "text/css; charset=utf-8"),
    "app.js": ("app.js", "text/javascript; charset=utf-8"),
    "library-deletion.js": ("library-deletion.js", "text/javascript; charset=utf-8"),
    "shell.js": ("shell.js", "text/javascript; charset=utf-8"),
    "app-kit.js": (UI_ROOT / "src/index.js", "text/javascript; charset=utf-8"),
    "app-kit.css": (UI_ROOT / "src/style.css", "text/css; charset=utf-8"),
}


class FixtureHandler(BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        path = urlsplit(self.path).path
        relative = path.removeprefix(INGRESS)
        if path == PANEL or path.startswith(PANEL + "/"):
            content = PANEL_HTML
            content_type = "text/html; charset=utf-8"
        elif path == SIDEBAR or path.startswith(SIDEBAR + "/"):
            content = PANEL_HTML.replace(PANEL.encode(), SIDEBAR.encode())
            content_type = "text/html; charset=utf-8"
        elif not path.startswith(INGRESS):
            self.send_error(404)
            return
        elif relative in {"theme-host/", "stock-theme-host/"}:
            theme = b"default" if relative == "stock-theme-host/" else b"fixture"
            content = (
                b"<!doctype html><html lang='en' style='color-scheme:dark;"
                b"--primary-background-color:#121b24;--card-background-color:#1a2632;"
                b"--primary-text-color:#edf4fa;--primary-color:#79cdeb'>"
                b"<title>Theme fixture</title><link rel='stylesheet' href='../app-kit.css'>"
                b"<home-assistant></home-assistant><script>document.querySelector('home-assistant').hass="
                b"{themes:{theme:'" + theme + b"',themes:{fixture:{}}}};</script>"
                b"<iframe title='Downloads ingress' "
                b"src='../' style='width:100%;height:900px;border:0'></iframe></html>"
            )
            content_type = "text/html; charset=utf-8"
        elif relative in ASSETS:
            filename, content_type = ASSETS[relative]
            content = (WEB_ROOT / filename).read_bytes()
            if filename == "index.html":
                content = content.replace(b"__DOWNLOADS_BASE__", INGRESS.encode())
        else:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(content)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(content)

    def log_message(self, _format: str, *args: object) -> None:
        pass


if __name__ == "__main__":
    with ThreadingHTTPServer(("127.0.0.1", 0), FixtureHandler) as server:
        print(server.server_port, flush=True)
        server.serve_forever()
