---
Status: accepted
---

# Unified Transport Layer over HTTP, UDS, and Named Pipe

`rclash_backend` implements `MihomoTransport` using `hyper 1.13`, `tokio-tungstenite 0.30`, and `tokio-rustls` + `webpki-roots` over a generic `AsyncRead + AsyncWrite + Unpin + Send` stream (`TcpStream`/TLS, `UnixStream`, and `NamedPipeClient`). Because Clash Verge Rev and local Mihomo setups default to Unix Domain Sockets on macOS/Linux and Named Pipes on Windows while remote controllers use HTTP/HTTPS + WebSocket, unifying REST and WebSocket framing over one stream abstraction avoids split client implementations.

## Considered Options

- **High-level `reqwest` + separate WebSocket client**: Does not support Windows Named Pipes or uniform `AsyncRead + AsyncWrite` WebSocket upgrades over UDS/Pipe without custom connectors anyway.

## Consequences

- Over UDS and Named Pipes, REST requests synthesize `Host: localhost` and WebSocket handshakes use `tokio_tungstenite::client_async_with_config` with `ws://localhost/<path>`, `Authorization: Bearer <secret>`, and `?token=<secret>`.
- Native JSON reads decode up to 128 KiB directly from bytes. Above that threshold a blocking Serde reader consumes the prefix and subsequent frames through a two-frame queue. The 64 MiB response limit also applies to chunked bodies. Dropping the request closes the queue and releases the reader. Home counts connection records without keeping the response or the records. The browser still uses Fetch.
- Native `/traffic` and `/memory` readers start at 4 KiB each and grow for larger frames. Connection snapshots and logs retain the default read buffer.
- Windows Named Pipe connections use an async retry/backoff loop (`5ms` → `100ms`, `2s` cap) on `ERROR_PIPE_BUSY (231)` alongside HTTP/1.1 keep-alive pooling.
- All dynamic URL path segments (proxy group/node names containing CJK, emoji, spaces, or `/`) are strictly percent-encoded (`percent-encoding`), batch delay tests use `GET /group/{name}/delay`, and auto-discovery classifies `401 Unauthorized` as `RequiresSecret` instead of unreachable.
- Remote HTTPS/WSS endpoints support system/bundled `webpki-roots` plus optional per-endpoint custom CA or LAN insecure override.
