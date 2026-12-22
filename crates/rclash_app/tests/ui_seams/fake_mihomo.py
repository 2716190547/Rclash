#!/usr/bin/env python3
import http.server, json, os, re, socket, socketserver, sys

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/version":
            body = b'{"meta":true,"version":"v1.19.34"}'
        elif self.path == "/configs":
            body = json.dumps({"mixed-port": mixed_port, "mode": "rule", "log-level": "info"}).encode()
        else:
            body = b'{}'
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *args):
        pass

class ThreadedTCPServer(socketserver.ThreadingMixIn, socketserver.TCPServer):
    allow_reuse_address = True
    daemon_threads = True

if hasattr(socketserver, "UnixStreamServer"):
    class ThreadedUnixServer(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
        daemon_threads = True

if __name__ == "__main__":
    if "-t" in sys.argv:
        sys.exit(0)

    cfg_path = sys.argv[sys.argv.index("-f") + 1]
    with open(cfg_path, "r") as f:
        cfg = f.read()

    mixed_port = int(re.search(r"^mixed-port:\s*(\d+)", cfg, re.MULTILINE).group(1))
    if os.path.basename(sys.argv[0]) == "listening-core":
        listener = socket.socket()
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind(("127.0.0.1", mixed_port))
        listener.listen()

    m_tcp = re.search(r"external-controller:\s*['\"]?([0-9.]+):(\d+)", cfg)
    m_unix = re.search(r"external-controller-unix:\s*['\"]?([^\s'\"]+)", cfg)
    if m_tcp:
        host, port = m_tcp.group(1), int(m_tcp.group(2))
        with ThreadedTCPServer((host, port), Handler) as srv:
            srv.serve_forever()
    elif m_unix:
        sock_path = m_unix.group(1)
        if os.path.exists(sock_path):
            os.unlink(sock_path)
        with ThreadedUnixServer(sock_path, Handler) as srv:
            srv.serve_forever()
