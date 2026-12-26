//! Offline test subscription for the temporary --mobile-preview library only.
use rclash_backend::{
    profile_sync::{SubscriptionRequest, SubscriptionSecrets},
    ProfileStore,
};
use rclash_core::{
    config::{AppPaths, Preferences, SubscriptionProxyMode},
    models::{ProxiesSnapshot, ProxyGroup, ProxyNode},
    CoreError,
};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

pub fn snapshot() -> ProxiesSnapshot {
    let mut data = ProxiesSnapshot::default();
    let mut names = Vec::new();
    for (city, delay) in [
        ("🇭🇰 香港", 26),
        ("🇯🇵 东京", 44),
        ("🇸🇬 新加坡", 67),
        ("🇺🇸 洛杉矶", 159),
        ("🇰🇷 首尔", 53),
        ("🇹🇼 台北", 38),
        ("🇬🇧 伦敦", 224),
        ("🇩🇪 法兰克福", 197),
        ("🇦🇺 悉尼", 182),
        ("🇨🇦 温哥华", 172),
        ("🇳🇱 阿姆斯特丹", 312),
        ("🇫🇷 巴黎", 209),
    ] {
        for line in 1..=3 {
            let name = format!(
                "{city} {line:02}{}",
                if line == 3 {
                    " · 流媒体解锁专线"
                } else {
                    ""
                }
            );
            let alive = !(city.ends_with("伦敦") && line == 3);
            data.nodes.insert(
                name.clone(),
                ProxyNode {
                    node_type: "Shadowsocks".into(),
                    alive,
                    udp: true,
                    delay: alive.then_some(delay + (line - 1) * 7),
                },
            );
            names.push(name);
        }
    }
    for (name, line) in [
        ("节点选择", 0),
        ("流媒体", 3),
        ("日常浏览", 1),
        ("游戏加速", 2),
    ] {
        let all: Vec<_> = names
            .iter()
            .enumerate()
            .filter(|(i, _)| line == 0 || i % 3 + 1 == line)
            .map(|(_, name)| name.clone())
            .collect();
        data.groups.push(ProxyGroup {
            name: name.into(),
            group_type: "Selector".into(),
            now: all[0].clone(),
            all: all.into(),
            ..Default::default()
        });
    }
    data
}

fn subscription() -> String {
    let data = snapshot();
    let mut yaml = String::from("proxies:\n");
    for (i, name) in data.nodes.keys().enumerate() {
        yaml.push_str(&format!("  - {{name: '{name}', type: ss, server: 192.0.2.{}, port: 443, cipher: aes-128-gcm, password: preview-only, udp: true}}\n", i+1));
    }
    yaml.push_str("proxy-groups:\n");
    for group in data.groups {
        yaml.push_str(&format!(
            "  - name: {}\n    type: select\n    proxies:\n",
            group.name
        ));
        for name in group.all.iter() {
            yaml.push_str(&format!("      - '{name}'\n"));
        }
    }
    yaml.push_str("rules:\n  - MATCH,节点选择\n");
    yaml
}

pub async fn seed(
    paths: &AppPaths,
    secrets: Arc<dyn SubscriptionSecrets>,
) -> Result<(), CoreError> {
    let store = ProfileStore::new(paths.clone());
    let mut index = store.try_load_index()?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let url = format!("http://{}/preview.yaml", listener.local_addr()?);
    let yaml = subscription();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/yaml; charset=utf-8\r\nSubscription-Userinfo: upload=3221225472; download=36507222016; total=107374182400\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{yaml}", yaml.len());
    // Serve only synthetic data until this preview's runtime is dropped.
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let _ = tokio::time::timeout(Duration::from_secs(2), async {
                let mut buf = [0; 8192];
                let mut used = 0;
                while used < buf.len() {
                    let n = socket.read(&mut buf[used..]).await?;
                    if n == 0 {
                        break;
                    }
                    used += n;
                    if buf[..used].windows(4).any(|w| w == b"\r\n\r\n") {
                        if buf.starts_with(b"GET /preview.yaml ") {
                            socket.write_all(response.as_bytes()).await?;
                        }
                        break;
                    }
                }
                Ok::<_, std::io::Error>(())
            })
            .await;
        }
    });
    SubscriptionRequest::add(
        "移动端测试订阅 · 36 节点".into(),
        &url,
        &Preferences::default(),
    )
    .with_options(SubscriptionProxyMode::Direct, "")
    .download(Some(secrets))
    .await?
    .publish(&store, &mut index)?;
    Ok(())
}
