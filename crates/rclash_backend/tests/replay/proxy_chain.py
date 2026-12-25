#!/usr/bin/env python3
"""Replay Concord's SOCKS5 dialer path with loopback servers and fresh state."""
import argparse
import contextlib
import http.server
import json
from pathlib import Path
import select
import socket
import socketserver
import struct
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request

LOOPBACK = "127.0.0.1"
TOKEN = "rclash" + "-local-chain-replay"
CORE_COMMIT = "fcd534e14290150415c52bff02509ad330499105"


def read_exact(stream, size):
    chunks = bytearray()
    while len(chunks) < size:
        chunk = stream.read(size - len(chunks))
        if not chunk:
            raise OSError("SOCKS peer closed the handshake")
        chunks.extend(chunk)
    return bytes(chunks)


class Trace:
    def __init__(self):
        self.events = []
        self.lock = threading.Lock()

    def add(self, actor, destination):
        with self.lock:
            self.events.append({"actor": actor, "destination": destination, "time_ns": time.time_ns()})

    def drain(self):
        with self.lock:
            events, self.events = self.events, []
        return events


class Target(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.trace.add("Target", self.path)
        self.send_response(200)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def do_HEAD(self):
        self.server.trace.add("Target", self.path)
        self.send_response(200)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def log_message(self, *args):
        pass


class Socks(socketserver.StreamRequestHandler):
    def handle(self):
        self.connection.settimeout(5)
        try:
            version, count = read_exact(self.rfile, 2)
            if version != 5 or 0 not in read_exact(self.rfile, count):
                return
            self.connection.sendall(bytes([5, 0]))
            if read_exact(self.rfile, 4) != bytes([5, 1, 0, 1]):
                return
            host = socket.inet_ntoa(read_exact(self.rfile, 4))
            (port,) = struct.unpack("!H", read_exact(self.rfile, 2))
            self.server.trace.add(self.server.actor, [host, port])
            if host != LOOPBACK or port != self.server.allowed or self.server.refuse:
                self.connection.sendall(bytes([5, 5, 0, 1]) + bytes(6))
                return
            with socket.create_connection((host, port), timeout=5) as upstream:
                self.connection.sendall(bytes([5, 0, 0, 1]) + bytes(6))
                while True:
                    ready, _, _ = select.select([self.connection, upstream], [], [], 5)
                    if not ready:
                        return
                    for source in ready:
                        data = source.recv(65536)
                        if not data:
                            return
                        other = upstream if source is self.connection else self.connection
                        other.sendall(data)
        except (OSError, ValueError, struct.error):
            return


class Server(socketserver.ThreadingTCPServer):
    daemon_threads = True


@contextlib.contextmanager
def run_server(handler, trace, actor=None, allowed=None):
    server_type = http.server.ThreadingHTTPServer if handler is Target else Server
    with server_type((LOOPBACK, 0), handler) as server:
        server.trace = trace
        server.actor = actor
        server.allowed = allowed
        server.refuse = False
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield server
        finally:
            server.shutdown()
            thread.join()


def replay(binary):
    app_commit = subprocess.run(
        ["git", "rev-parse", "HEAD"],
        cwd=Path(__file__).resolve().parents[4],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()
    trace = Trace()
    with contextlib.ExitStack() as stack:
        target = stack.enter_context(run_server(Target, trace))
        target_port = target.server_address[1]
        landing = stack.enter_context(run_server(Socks, trace, "Exit", target_port))
        exit_port = landing.server_address[1]
        hops = {name: stack.enter_context(run_server(Socks, trace, name, exit_port))
                for name in ("Hop-A", "Hop-B")}
        with socket.socket() as controller, socket.socket() as proxy:
            controller.bind((LOOPBACK, 0))
            proxy.bind((LOOPBACK, 0))
            control_port, proxy_port = controller.getsockname()[1], proxy.getsockname()[1]
        directory = Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="rclash-chain-")))
        fixture = {
            "mixed-port": proxy_port,
            "bind-address": LOOPBACK,
            "allow-lan": False,
            "tun": {"enable": False},
            "external-controller": f"{LOOPBACK}:{control_port}",
            "secret": TOKEN,
            "unified-delay": False,
            "proxies": [
                {"name": name, "type": "socks5", "server": LOOPBACK,
                 "port": server.server_address[1]} for name, server in hops.items()
            ] + [{"name": "Exit", "type": "socks5", "server": LOOPBACK,
                  "port": exit_port, "dialer-proxy": "Upstream"}],
            "proxy-groups": [{"name": "Upstream", "type": "select",
                              "proxies": list(hops), "default-selected": "Hop-A"}],
            "rules": ["MATCH,Exit"],
        }
        config = directory / "chain.yaml"
        config.write_text(json.dumps(fixture), encoding="utf-8")
        log = stack.enter_context((directory / "concord.log").open("w+"))
        process = subprocess.Popen(
            [str(binary), "run", "-d", str(directory), "-c", str(config)],
            stdout=log,
            stderr=subprocess.STDOUT,
        )

        def stop():
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()

        stack.callback(stop)
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

        def request(path, data=None):
            endpoint = f"http://{LOOPBACK}:{control_port}{path}"
            req = urllib.request.Request(endpoint, data=data,
                                         method="PUT" if data is not None else "GET",
                                         headers={"Authorization": f"Bearer {TOKEN}",
                                                  "Content-Type": "application/json"})
            with opener.open(req, timeout=5) as response:
                return response.read()

        deadline = time.monotonic() + 10
        while True:
            try:
                version = json.loads(request("/version"))["version"]
                break
            except (OSError, ValueError, KeyError):
                if process.poll() is not None or time.monotonic() >= deadline:
                    log.seek(0)
                    raise RuntimeError(f"Isolated Concord did not start\n{log.read()}") from None
                time.sleep(0.05)
        print(json.dumps({"version": version, "app_commit": app_commit,
                          "core_commit": CORE_COMMIT,
                          "protocol": "SOCKS5", "binary": str(binary)}))

        for hop, case, fail in [("Hop-A", "first", False), ("Hop-B", "switched", False),
                                ("Hop-B", "upstream-refused", True)]:
            request("/proxies/Upstream", json.dumps({"name": hop}).encode())
            hops[hop].refuse = fail
            trace.drain()
            path = f"/{case}"
            query = urllib.parse.urlencode({"url": f"http://{LOOPBACK}:{target_port}{path}",
                                           "timeout": 3000, "expected": "200"})
            try:
                delay = json.loads(request(f"/proxies/Exit/delay?{query}"))["delay"]
                status = 200
            except urllib.error.HTTPError as error:
                status, delay = error.code, None
                error.close()
            observed = trace.drain()
            expected = [(hop, [LOOPBACK, exit_port])]
            if not fail:
                expected += [("Exit", [LOOPBACK, target_port]), ("Target", path)]
            print(json.dumps({"case": case, "status": status, "delay_ms": delay, "trace": observed}))
            assert [(event["actor"], event["destination"]) for event in observed] == expected, case
            assert (status in (503, 504) and delay is None) if fail else (status == 200 and delay > 0), case


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("concord", type=Path, help="path to the pinned Concord executable")
    replay(parser.parse_args().concord.resolve(strict=True))
