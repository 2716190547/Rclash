"""Run a desktop preview against two disposable loopback controllers."""
import base64
import hashlib
import json
import os
import plistlib
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from urllib.parse import unquote

from fake_mihomo import Handler, ThreadedTCPServer

NODES = [
    ("香港 01", "Trojan", 24),
    ("东京 02", "VLESS", 47),
    ("新加坡 03", "Shadowsocks", 65),
    ("首尔 04", "Trojan", 81),
    ("洛杉矶 05", "VMess", 158),
    ("法兰克福 06", "VLESS", 213),
]
GROUPS = {"常用代理": [0, 1, 2, 3, 4, 5], "流媒体": [3, 4, 1]}


def snapshot(index):
    proxies = {name: {"type": kind, "alive": i != 5, "history": [{"delay": delay}]}
               for i, (name, kind, delay) in enumerate(NODES)}
    for group, ids in GROUPS.items():
        nodes = [NODES[i][0] for i in ids]
        proxies[group] = {"type": "Selector", "all": nodes, "now": nodes[index]}
    if "--large-grid" in sys.argv[2:]:
        names = [f"Sample {i:05}" for i in range(10000)]
        for i, name in enumerate(names):
            proxies[name] = {"type": "VLESS", "alive": True, "history": [{"delay": 10 + i % 500}]}
        proxies["大分组"] = {"type": "Selector", "all": names, "now": names[index]}
    return proxies


def connections(label, tick):
    # Alternately retire and restore the first record for detail selection.
    count = 10000
    return {"downloadTotal": 2 * tick * count, "uploadTotal": tick * count, "connections": [
        {"id": f"{label}-{i}", "metadata": {"host": f"{label}-host-{i}.invalid", "network": "tcp"},
         "chains": ["常用代理"], "upload": i + tick, "download": 2 * (i + tick)}
        for i in range(int(tick % 6 >= 3), count)]}


class Preview(Handler):
    protocol_version = "HTTP/1.1"

    def stream(self, path):
        # Only server-to-client text frames are needed for this loopback fixture.
        key = self.headers.get("Sec-WebSocket-Key")
        if not key or path not in ("/traffic", "/memory", "/connections", "/logs"):
            return self.reply({}, 400)
        nonce = (key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")
        self.send_response(101)
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", base64.b64encode(hashlib.sha1(nonce).digest()).decode())
        self.end_headers()
        self.close_connection = True
        label = self.server.label
        print(label, "OPEN", path, flush=True)
        try:
            tick = 0
            while True:
                tick += 1
                if path == "/connections":
                    value = connections(label, tick)
                elif path == "/logs":
                    value = {"type": "info", "payload": f"{label} sample {tick} host-{tick}.invalid"}
                elif path == "/traffic":
                    value = {"up": 3000 * (tick % 5 + 1), "down": 10000 * (tick % 8 + 1)}
                else:
                    value = {"inuse": 32000000 + 5000 * (tick % 10)}
                data = json.dumps(value).encode()
                if len(data) < 126:
                    header = bytes([129, len(data)])
                elif len(data) < 65536:
                    header = struct.pack("!BBH", 129, 126, len(data))
                else:
                    header = struct.pack("!BBQ", 129, 127, len(data))
                self.wfile.write(header + data)
                time.sleep(1)
        except (BrokenPipeError, ConnectionResetError):
            pass
        finally:
            print(label, "CLOSE", path, flush=True)

    def reply(self, value, status=200):
        body = json.dumps(value, ensure_ascii=False).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        try:
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            pass  # The UI may have switched endpoints.

    def do_GET(self):
        if self.headers.get("Upgrade", "").lower() == "websocket":
            return self.stream(self.path.split("?")[0])
        if self.path == "/subscription.yaml":
            self.server.downloads += 1
            attempt = self.server.downloads
            print(self.server.label, "GET subscription", attempt, flush=True)
            time.sleep(0.5)
            if attempt % 3 == 2:
                return self.reply({"error": "fixture subscription unavailable"})
            if attempt % 3 == 0:
                return self.reply({"error": "fixture offline"}, 503)
            body = self.server.subscription + f"# revision {attempt}\n".encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/yaml")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Profile-Update-Interval", "6")
            self.send_header("Subscription-Userinfo", "upload=50; download=120; total=10000")
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path == "/proxies":
            print(self.server.label, "GET /proxies", flush=True)
            self.reply({"proxies": self.server.proxies})
        elif self.path.startswith("/proxies/") and self.path.split("?")[0].endswith("/delay"):
            name = unquote(self.path.split("?")[0][len("/proxies/"):-len("/delay")])
            if name not in self.server.proxies:
                return self.reply({}, 404)
            print(self.server.label, "GET delay", name, flush=True)
            time.sleep(1.5 if name == NODES[2][0] else 0.15)
            if name == NODES[5][0]:
                return self.reply({"message": "timeout"}, 504)
            node = self.server.proxies[name]
            delay = node["history"][-1]["delay"] + 7
            node["history"] = [{"delay": delay}]
            self.reply({"delay": delay})
        elif self.path == "/connections":
            self.reply(connections(self.server.label, 0))
        elif self.path == "/rules":
            self.reply({"rules": [{"type": "DOMAIN", "payload": f"{self.server.label}.invalid", "proxy": "流媒体"},
                                  {"type": "MATCH", "payload": "", "proxy": "常用代理"}]})
        elif self.path == "/configs":
            self.reply({"mode": self.server.mode})
        elif self.path in ("/providers/proxies", "/providers/rules"):
            self.reply({"providers": {f"preview-{self.server.label}": {"vehicleType": "File"}}})
        else:
            super().do_GET()

    def do_PATCH(self):
        if self.path != "/configs":
            return self.reply({}, 404)
        mode = json.loads(self.rfile.read(int(self.headers["Content-Length"]))).get("mode")
        if mode not in ("rule", "global", "direct"):
            return self.reply({}, 400)
        print(self.server.label, "PATCH mode", mode, flush=True)
        time.sleep(0.35)
        if self.server.label == "B" and mode == "direct":
            return self.reply({"message": "mode rejected"}, 503)
        self.server.mode = mode
        self.reply({})

    def do_PUT(self):
        if self.path.startswith(("/providers/rules/", "/providers/proxies/")):
            print(self.server.label, "PUT", self.path, flush=True)
            time.sleep(0.35)
            return self.reply({})
        group = unquote(self.path.removeprefix("/proxies/"))
        node = json.loads(self.rfile.read(int(self.headers["Content-Length"])))["name"]
        target = self.server.proxies.get(group, {})
        if node not in target.get("all", []):
            return self.reply({"message": "unknown selection"}, 400)
        print(self.server.label, "PUT", group, node, flush=True)
        time.sleep(2 if node == NODES[2][0] else 0.35)
        if node == NODES[5][0]:
            return self.reply({"message": "节点不可用"}, 503)
        target["now"] = node
        self.reply({})


def run(directory):
    (directory / "subscription.yaml").write_text(
        "proxies:\n  - {name: 香港 01, type: http, server: example.invalid, port: 8080}\n"
        "proxy-groups:\n  - {name: 常用代理, type: select, proxies: [香港 01]}\n"
        "rules: ['MATCH,常用代理']\n", encoding="utf-8")
    endpoints = []
    for i, label in enumerate(("A", "B")):
        server = ThreadedTCPServer(("127.0.0.1", 0), Preview)
        server.label = label
        server.downloads = 0
        server.subscription = (directory / "subscription.yaml").read_bytes()
        print(label, "fixture:", f"http://127.0.0.1:{server.server_address[1]}/subscription.yaml", flush=True)
        server.mode = "rule"
        server.proxies = snapshot(i)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        endpoints.append({"id": label, "name": f"端点 {label}", "transport": {
            "kind": "http", "base_url": f"http://127.0.0.1:{server.server_address[1]}"}})
    (directory / "override.yaml").write_text("prepend-rules: ['DOMAIN,example.invalid,DIRECT']\n")
    print("Preview:", directory, flush=True)
    executable = Path(sys.argv[1]).resolve()
    if sys.platform == "darwin":
        # Keep the preview distinct from the installed application in Dock and accessibility.
        ui = "Rune" if executable.name == "rclash_rune" else "GPUI"
        name = f"Rclash {ui} Preview"
        contents = directory / f"{name}.app" / "Contents"
        binary = contents / "MacOS" / executable.name
        binary.parent.mkdir(parents=True)
        shutil.copy2(executable, binary)
        (contents / "Info.plist").write_bytes(plistlib.dumps({
            "CFBundleName": name, "CFBundleDisplayName": name,
            "CFBundleExecutable": binary.name, "CFBundlePackageType": "APPL",
            "CFBundleIdentifier": f"io.rclash.preview.{ui.lower()}",
            "NSHighResolutionCapable": True,
        }))
        executable = binary
    env = dict(os.environ, TMPDIR=str(directory), TEMP=str(directory), TMP=str(directory))
    return subprocess.call([executable, json.dumps(endpoints)], cwd=directory, env=env)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="rclash-preview-") as root:
        sys.exit(run(Path(root)))
