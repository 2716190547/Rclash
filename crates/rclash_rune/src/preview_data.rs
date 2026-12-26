//! Offline test subscription for the temporary --mobile-preview library only.
use rclash_backend::{
    profile_sync::{SubscriptionRequest, SubscriptionSecrets},
    ProfileStore,
};
use rclash_core::{
    config::{AppPaths, Preferences, SubscriptionProxyMode},
    models::{ProxiesSnapshot, ProxyCandidates, ProxyGroup, ProxyNode},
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
                name.clone().into(),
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
        let all: ProxyCandidates = names
            .iter()
            .enumerate()
            .filter(|(i, _)| line == 0 || i % 3 + 1 == line)
            .map(|(_, name)| name.into())
            .collect();
        data.groups.push(ProxyGroup {
            name: name.into(),
            group_type: "Selector".into(),
            now: all[0].to_string(),
            all,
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

use crate::Client;
use rclash_backend::{ExitIpInfo, ServiceProbeStatus};
use rclash_core::models::{EndpointHealth, TrafficSample};
use std::time::Instant;

impl Client {
    pub(super) fn measure_preview(&mut self, names: &[impl AsRef<str>]) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let requests = self
            .session
            .begin_delays(snapshot, names.iter().map(AsRef::as_ref));
        if requests.is_empty() {
            return;
        }
        let epoch = self.session.epoch;
        let app = self.app.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(650)).await;
            app.update_if(move |s, tx| {
                if !s.simulating_connection() || s.session.epoch != epoch {
                    return false;
                }
                let Some(snapshot) = s.snapshot.as_mut() else {
                    return false;
                };
                for request in requests {
                    let delay = snapshot.resolve_node_delay(&request.name);
                    s.session.finish_delay(request, delay, snapshot);
                }
                snapshot.recompute_group_delays();
                tx.animated();
                true
            });
        });
    }

    pub(super) fn toggle_preview(&mut self) {
        self.error = None;
        if self.session.health != EndpointHealth::Disconnected {
            self.session.disconnect();
            self.connected_at = None;
            self.exit_ip = None;
            self.data.traffic.clear();
            self.data.connections.upload_total = 0;
            self.data.connections.download_total = 0;
            for probe in &mut self.service_probes {
                probe.status = ServiceProbeStatus::Idle;
            }
            self.sync_page();
            return;
        }

        self.session.health = EndpointHealth::Reconnecting;
        let epoch = self.session.epoch;
        let app = self.app.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(650)).await;
            app.update_if(move |s, tx| {
                if !s.simulating_connection()
                    || s.session.epoch != epoch
                    || s.session.health != EndpointHealth::Reconnecting
                {
                    return false;
                }
                s.session.health = EndpointHealth::Connected;
                s.connected_at = Some(Instant::now());
                s.preview_exit();
                s.sync_page();
                tx.animated();
                true
            });
        });
    }

    pub(super) fn preview_exit(&mut self) {
        if self.session.health != EndpointHealth::Connected {
            return;
        }
        let group = self.home_selector_group();
        let name = group.map(|g| g.now.as_str()).unwrap_or("");
        let code = name
            .chars()
            .take(2)
            .filter_map(|ch| {
                let i = (ch as u32).checked_sub(0x1f1e6)?;
                (i < 26).then(|| (b'A' + i as u8) as char)
            })
            .collect();
        let id = self
            .snapshot
            .as_ref()
            .and_then(|s| s.nodes.keys().position(|k| k == name))
            .unwrap_or(0);
        self.exit_ip = Some(ExitIpInfo {
            ip: format!("203.0.113.{}", id + 1),
            country_code: code,
            org: "Rclash Preview".into(),
            is_datacenter: None,
        });
        for (i, probe) in self.service_probes.iter_mut().enumerate() {
            probe.status = ServiceProbeStatus::Ok(28 + id as u32 + 17 * i as u32);
        }
    }

    pub(super) fn preview_traffic(&mut self) {
        let Some(start) = self.connected_at else {
            return;
        };
        let revision = self.page_revision;
        let app = self.app.clone();
        self.page_tasks.spawn_on(
            async move {
                loop {
                    let seconds = start.elapsed().as_secs();
                    app.update_if(move |s, _| {
                        if s.page_revision != revision || !s.simulating_connection() {
                            return false;
                        }
                        let up = (32 + seconds * 29 % 130) * 1024;
                        let down = (230 + seconds * 391 % 1800) * 1024;
                        s.data.traffic.push(TrafficSample {
                            up,
                            down,
                            timestamp_secs: seconds,
                            ..Default::default()
                        });
                        s.data.connections.upload_total += up;
                        s.data.connections.download_total += down;
                        true
                    });
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            },
            &self.runtime,
        );
    }
}
