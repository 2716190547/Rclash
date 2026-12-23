use crate::subscription::{fetch_url, probe_url_via_proxy, ProxyProbeOutcome};
use rclash_core::{config::SubscriptionProxyMode, traits::CoreBackend};
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExitIpInfo {
    pub ip: String,
    pub country_code: String,
    pub org: String,
    pub is_datacenter: Option<bool>,
}

impl ExitIpInfo {
    pub fn parse(body: &[u8]) -> Option<Self> {
        let data: serde_json::Value = serde_json::from_slice(body).ok()?;
        let field = |key: &str| {
            data.get(key)?
                .as_str()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        };
        if field("status").is_some_and(|status| status != "success") {
            return None;
        }
        let ip = field("query").or_else(|| field("ip"))?;
        ip.parse::<std::net::IpAddr>().ok()?;
        Some(Self {
            ip: ip.to_owned(),
            country_code: field("countryCode")
                .or_else(|| field("country_code"))
                .unwrap_or_default()
                .to_owned(),
            org: field("org")
                .or_else(|| field("organization"))
                .or_else(|| field("isp"))
                .unwrap_or_default()
                .to_owned(),
            is_datacenter: data.get("hosting").and_then(|value| value.as_bool()),
        })
    }
}

pub async fn fetch_exit_ip(proxy_addr: Option<&str>, timeout: Duration) -> Option<ExitIpInfo> {
    let proxy_mode = if proxy_addr.is_some() {
        SubscriptionProxyMode::ViaProxy
    } else {
        SubscriptionProxyMode::Direct
    };
    for url in [
        "http://ip-api.com/json/?fields=status,countryCode,isp,org,hosting,query",
        "https://api.ip.sb/geoip",
    ] {
        let request = fetch_url(url, "Rclash/1.0", proxy_mode, proxy_addr);
        let Ok(Ok(response)) = tokio::time::timeout(timeout, request).await else {
            continue;
        };
        if response.status == 200 {
            if let Some(info) = ExitIpInfo::parse(&response.body) {
                return Some(info);
            }
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceProbeStatus {
    Idle,
    Probing,
    Ok(u32),
    Failed,
}

#[derive(Debug, Clone)]
pub struct ServiceProbeEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub badge: &'static str,
    pub url: &'static str,
    pub status: ServiceProbeStatus,
    pub generation: u64,
}

impl ServiceProbeEntry {
    pub fn default_probes() -> Vec<Self> {
        vec![
            Self {
                id: "google",
                name: "Google",
                badge: "G",
                url: "https://www.gstatic.com/generate_204",
                status: ServiceProbeStatus::Idle,
                generation: 0,
            },
            Self {
                id: "github",
                name: "GitHub",
                badge: "GH",
                url: "https://github.com",
                status: ServiceProbeStatus::Idle,
                generation: 0,
            },
            Self {
                id: "youtube",
                name: "YouTube",
                badge: "YT",
                url: "https://www.youtube.com/generate_204",
                status: ServiceProbeStatus::Idle,
                generation: 0,
            },
            Self {
                id: "openai",
                name: "OpenAI",
                badge: "AI",
                url: "https://openai.com",
                status: ServiceProbeStatus::Idle,
                generation: 0,
            },
        ]
    }
}

pub async fn probe_service_url(
    backend: &dyn CoreBackend,
    local_proxy: Option<&str>,
    target_node: &str,
    url: &str,
    timeout_ms: u32,
) -> ServiceProbeStatus {
    if let Some(proxy_addr) = local_proxy {
        match probe_url_via_proxy(url, proxy_addr, timeout_ms).await {
            ProxyProbeOutcome::Ok(ms) => return ServiceProbeStatus::Ok(ms),
            ProxyProbeOutcome::Failed => return ServiceProbeStatus::Failed,
            ProxyProbeOutcome::ProxyUnreachable => {}
        }
    }
    match backend
        .test_proxy_delay(target_node.to_owned(), url.to_owned(), timeout_ms)
        .await
    {
        Ok(ms) if ms > 0 => ServiceProbeStatus::Ok(ms),
        _ => ServiceProbeStatus::Failed,
    }
}

pub fn current_process_rss_bytes() -> u64 {
    #[cfg(target_os = "macos")]
    unsafe {
        #[repr(C)]
        struct TaskVmInfoRev1 {
            virtual_size: u64,
            region_count: i32,
            page_size: i32,
            resident_size: u64,
            resident_size_peak: u64,
            device: u64,
            device_peak: u64,
            internal: u64,
            internal_peak: u64,
            external: u64,
            external_peak: u64,
            reusable: u64,
            reusable_peak: u64,
            purgeable_volatile_pmap: u64,
            purgeable_volatile_resident: u64,
            purgeable_volatile_virtual: u64,
            compressed: u64,
            compressed_peak: u64,
            compressed_lifetime: u64,
            phys_footprint: u64,
        }
        extern "C" {
            static mach_task_self_: u32;
            fn task_info(
                target_task: u32,
                flavor: u32,
                task_info_out: *mut TaskVmInfoRev1,
                task_info_out_count: *mut u32,
            ) -> i32;
        }
        const TASK_VM_INFO: u32 = 22;
        let mut info = std::mem::zeroed::<TaskVmInfoRev1>();
        let mut count = (std::mem::size_of::<TaskVmInfoRev1>() / std::mem::size_of::<u32>()) as u32;
        let status = task_info(mach_task_self_, TASK_VM_INFO, &mut info, &mut count);
        if status == 0 {
            if info.phys_footprint > 0 {
                info.phys_footprint
            } else {
                info.resident_size
            }
        } else {
            0
        }
    }
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| {
                status.lines().find_map(|line| {
                    line.strip_prefix("VmRSS:")?
                        .split_whitespace()
                        .next()?
                        .parse::<u64>()
                        .ok()
                })
            })
            .unwrap_or_default()
            .saturating_mul(1024)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        0
    }
}
