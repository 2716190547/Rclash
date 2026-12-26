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
    fetch_exit_ip_detail(proxy_addr, timeout).await.ok()
}

/// Keep each failed attempt separate. Never include the source's response body.
pub async fn fetch_exit_ip_detail(
    proxy_addr: Option<&str>,
    timeout: Duration,
) -> Result<ExitIpInfo, String> {
    let proxy_mode = if proxy_addr.is_some() {
        SubscriptionProxyMode::ViaProxy
    } else {
        SubscriptionProxyMode::Direct
    };
    let mut failures = Vec::new();
    for (host, url) in [
        (
            "ip-api.com",
            "http://ip-api.com/json/?fields=status,countryCode,isp,org,hosting,query",
        ),
        ("api.ip.sb", "https://api.ip.sb/geoip"),
    ] {
        let request = fetch_url(url, "Rclash/1.0", proxy_mode, proxy_addr);
        let reason = match tokio::time::timeout(timeout, request).await {
            Err(_) => format!("timeout ({} ms)", timeout.as_millis()),
            Ok(Err(err)) => rclash_core::buffers::redact_secrets(&err.to_string())
                .chars()
                .filter(|c| !c.is_control())
                .take(160)
                .collect(),
            Ok(Ok(response)) if response.status != 200 => format!("HTTP {}", response.status),
            Ok(Ok(response)) => match ExitIpInfo::parse(&response.body) {
                Some(info) => return Ok(info),
                None => "invalid IP response".into(),
            },
        };
        failures.push(format!("{host} · {reason}"));
    }
    Err(failures.join(" / "))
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

/// Keep the measurement with the value so the UI can identify a fallback sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessMemory {
    Resident(u64),
    PhysicalFootprint(u64),
    PrivateWorkingSet(u64),
    #[cfg(any(target_os = "linux", target_os = "android", test))]
    Proportional {
        pss: u64,
        rss: u64,
        private: Option<u64>,
        anon: Option<u64>,
    },
}

impl ProcessMemory {
    pub fn bytes(self) -> u64 {
        match self {
            Self::Resident(n) | Self::PhysicalFootprint(n) | Self::PrivateWorkingSet(n) => n,
            #[cfg(any(target_os = "linux", target_os = "android", test))]
            Self::Proportional { pss, .. } => pss,
        }
    }

    #[cfg(any(windows, test))]
    fn windows(working_set: usize, private: usize) -> Self {
        // Older Windows builds can accept a larger buffer but fill only the prefix.
        if private > 0 {
            Self::PrivateWorkingSet(private as u64)
        } else {
            Self::Resident(working_set as u64)
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "android", test))]
fn parse_rollup(text: &str) -> Option<ProcessMemory> {
    let bytes = |key: &str| {
        let mut fields = text
            .lines()
            .find_map(|line| line.strip_prefix(key))?
            .split_whitespace();
        let kib = fields.next()?.parse::<u64>().ok()?;
        (fields.next()? == "kB").then_some(())?;
        kib.checked_mul(1024)
    };
    let pss = bytes("Pss:")?;
    let rss = bytes("Rss:")?;
    if pss == 0 || pss > rss {
        return None;
    }
    Some(ProcessMemory::Proportional {
        pss,
        rss,
        private: bytes("Private_Clean:")
            .zip(bytes("Private_Dirty:"))
            .and_then(|(clean, dirty)| clean.checked_add(dirty)),
        anon: bytes("Pss_Anon:"),
    })
}

pub fn current_process_memory() -> ProcessMemory {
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
                ProcessMemory::PhysicalFootprint(info.phys_footprint)
            } else {
                ProcessMemory::Resident(info.resident_size)
            }
        } else {
            ProcessMemory::Resident(0)
        }
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        if let Some(memory) = std::fs::read_to_string("/proc/self/smaps_rollup")
            .ok()
            .and_then(|rollup| parse_rollup(&rollup))
        {
            return memory;
        }
        let bytes = std::fs::read_to_string("/proc/self/status")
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
            .saturating_mul(1024);
        ProcessMemory::Resident(bytes)
    }
    #[cfg(target_os = "windows")]
    {
        windows_counters().map_or(ProcessMemory::Resident(0), |c| {
            ProcessMemory::windows(c.WorkingSetSize, c.PrivateWorkingSetSize)
        })
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "linux",
        target_os = "android",
        target_os = "windows"
    )))]
    {
        ProcessMemory::Resident(0)
    }
}

#[cfg(windows)]
use windows_sys::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS_EX2;

#[cfg(windows)]
pub fn windows_counters() -> Option<PROCESS_MEMORY_COUNTERS_EX2> {
    use windows_sys::Win32::System::{
        ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        Threading::GetCurrentProcess,
    };
    // All three versions have the same prefix. Keep unsupported fields zero.
    for size in [
        std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>(),
        std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>(),
        std::mem::size_of::<PROCESS_MEMORY_COUNTERS>(),
    ] {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: size as u32,
            ..Default::default()
        };
        // SAFETY: the supplied writable buffer covers every requested prefix.
        if unsafe {
            K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                std::ptr::addr_of_mut!(counters).cast(),
                size as u32,
            )
        } != 0
        {
            return Some(counters);
        }
    }
    None
}

/// Ask the Windows heap manager to decommit unused cache pages. This can
/// touch all heaps in this process, so only run after hiding the UI.
#[cfg(windows)]
pub fn optimize_windows_heaps() {
    use windows_sys::Win32::System::{
        Memory::{HeapOptimizeResources, HeapSetInformation},
        SystemServices::{
            HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
        },
    };
    let info = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
        Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
        Flags: 0,
    };
    // SAFETY: null selects the process heaps for HeapOptimizeResources.
    // The versioned input is valid for the duration of this synchronous call.
    unsafe {
        let _ = HeapSetInformation(
            std::ptr::null_mut(),
            HeapOptimizeResources,
            std::ptr::addr_of!(info).cast(),
            std::mem::size_of_val(&info),
        );
    }
}

#[cfg(windows)]
pub fn windows_stack_rvas() -> String {
    use windows_sys::Win32::System::{
        Diagnostics::Debug::RtlCaptureStackBackTrace,
        LibraryLoader::GetModuleHandleW,
        ProcessStatus::{K32GetModuleInformation, MODULEINFO},
        Threading::GetCurrentProcess,
    };
    let mut module = MODULEINFO::default();
    let mut frames = [std::ptr::null_mut(); 48];
    // SAFETY: query our own executable, with live buffers of the exact sizes
    // passed to the OS. Never dereference any captured return address.
    let count = unsafe {
        let exe = GetModuleHandleW(std::ptr::null());
        if exe.is_null()
            || K32GetModuleInformation(
                GetCurrentProcess(),
                exe,
                &mut module,
                std::mem::size_of::<MODULEINFO>() as u32,
            ) == 0
        {
            return String::new();
        }
        RtlCaptureStackBackTrace(
            1,
            frames.len() as u32,
            frames.as_mut_ptr(),
            std::ptr::null_mut(),
        )
    };
    // Avoid loading DbgHelp in the panic hook. Symbolize offline.
    format_call_sites(
        module.lpBaseOfDll as usize,
        module.SizeOfImage as usize,
        frames.into_iter().take(count as usize).map(|p| p as usize),
    )
}

#[cfg(any(windows, test))]
fn format_call_sites(base: usize, size: usize, frames: impl Iterator<Item = usize>) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for address in frames {
        // Use the byte before the return address to select the calling line.
        if let Some(rva) = address
            .checked_sub(base)
            .and_then(|n| n.checked_sub(1))
            .filter(|&n| n < size)
        {
            let _ = write!(out, " 0x{rva:x}");
        }
    }
    out
}

pub use rclash_core::trim_process_working_set;

/// Stream samples take precedence over the slower connections snapshot.
/// A zero frame is a chart origin or an unavailable counter, never a live RSS.
#[derive(Default)]
pub struct MemoryClock {
    live: Option<std::time::Instant>,
    updated: Option<std::time::Instant>,
}
impl MemoryClock {
    pub fn observe(
        &mut self,
        bytes: Option<u64>,
        live: bool,
        now: std::time::Instant,
    ) -> Option<u64> {
        let bytes = bytes.filter(|&n| n > 0)?;
        if self.updated.is_some_and(|at| at > now) {
            return None;
        }
        if live {
            self.live = Some(now);
        } else if self
            .live
            .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(3))
        {
            return None;
        }
        self.updated = Some(now);
        Some(bytes)
    }

    pub fn stale(&self, now: std::time::Instant) -> bool {
        self.updated
            .is_some_and(|at| now.saturating_duration_since(at) > Duration::from_secs(10))
    }
}

#[cfg(test)]
mod memory_tests {
    use super::*;
    #[test]
    fn rollup_uses_exact_keys_and_allows_older_kernels() {
        let counters =
            "Pss_Anon: 10 kB\nRss: 25 kB\nPss: 15 kB\nPrivate_Clean: 3 kB\nPrivate_Dirty: 5 kB";
        assert_eq!(
            parse_rollup(counters),
            Some(ProcessMemory::Proportional {
                pss: 15 * 1024,
                rss: 25 * 1024,
                private: Some(8 * 1024),
                anon: Some(10 * 1024)
            })
        );
        assert_eq!(parse_rollup("Rss: 12 kB\nPss: 8 kB").unwrap().bytes(), 8192);
        assert_eq!(parse_rollup("Rss: 12 kB\nPss_Anon: 4 kB"), None);
        assert_eq!(parse_rollup("Rss: 12 kB\nPss: 15 kB"), None);
        assert_eq!(parse_rollup("Rss: 12 kB\nPss: 0 kB"), None);
        assert_eq!(parse_rollup("Rss: 12 kB\nPss: 1 MB"), None);
    }

    #[test]
    fn stack_report_only_keeps_relative_call_sites_inside_the_executable() {
        for base in [0x1000, 0x40000] {
            let frames = [
                0,
                base - 1,
                base,
                base + 1,
                base + 16,
                base + 17,
                usize::MAX,
            ];
            assert_eq!(format_call_sites(base, 16, frames.into_iter()), " 0x0 0xf");
        }
    }

    #[test]
    fn windows_memory_distinguishes_private_pages_from_legacy_working_sets() {
        assert_eq!(
            ProcessMemory::windows(8192, 4096),
            ProcessMemory::PrivateWorkingSet(4096)
        );
        assert_eq!(
            ProcessMemory::windows(8192, 0),
            ProcessMemory::Resident(8192)
        );
        assert_eq!(ProcessMemory::windows(0, 0).bytes(), 0);
    }

    #[test]
    fn prefer_live_and_expire_disconnected_samples() {
        let mut clock = MemoryClock::default();
        let start = std::time::Instant::now();
        assert_eq!(clock.observe(Some(12), false, start), Some(12));
        assert_eq!(clock.observe(Some(0), true, start), None);
        assert_eq!(clock.observe(Some(24), true, start), Some(24));
        assert_eq!(clock.observe(Some(11), false, start), None);
        assert_eq!(
            clock.observe(Some(16), false, start + Duration::from_secs(3)),
            Some(16)
        );
        assert!(clock.stale(start + Duration::from_secs(14)));
    }
}
