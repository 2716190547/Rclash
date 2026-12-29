---
title: Web Controller
description: Serve the WebAssembly interface, connect to an existing core and troubleshoot browser errors.
---

The browser can switch modes and nodes and inspect connections and rules on an existing Concord or Mihomo core. To route traffic from your own device, configure [System Proxy or TUN](../traffic/) or use the [mobile VPN](../mobile/).

## Serve the files

Download `web-wasm.zip` from [Download & Install](../../download/). Extract it with its directory structure intact. Serve the directory containing `index.html` over HTTP or HTTPS and return `application/wasm` for `.wasm` files. Opening the HTML file directly from disk can prevent the modules from loading.

Prefer a single HTTPS origin. For example, host the UI at `https://proxy.example.com/ui/` and forward requests under `/api/` on that host to the core's controller. Replace these example paths with your own.

## Connect and make a change

1. Open the page and enter `https://proxy.example.com/api` under **连接远程控制器** (Connect to remote controller). Use the controller's base URL. The mixed port handles proxy traffic.
2. Enter the controller secret, if configured, in **Secret**. The URL cannot contain a username, password, query string or fragment.
3. Click **连接** (Connect) and check the core details. After selecting a node, send a new request from a device using that core. Click **刷新** (Refresh) on the connections page to see its route.

The page loads data on demand. The secret lasts for the current connection only. **断开** (Disconnect) clears the session. The remote core keeps running with its current mode and node selections.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| Stuck loading | Open the page over HTTP or HTTPS. Check the JS and WASM paths and the WASM response type. |
| HTTP 401 | Verify the controller secret and check that any reverse proxy forwards the `Authorization` header. |
| HTTP 404 or unrecognized data | Check the API prefix. If the endpoint returns HTML, route API requests to the core. |
| HTTPS or cross-origin error | Check reachability from the browser's device. Use HTTPS for the controller when the page uses HTTPS. Check certificates, cross-origin permissions and redirects. The client rejects API redirects. |
