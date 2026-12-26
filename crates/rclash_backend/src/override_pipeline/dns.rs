//! Reuse the same encrypted defaults for an unconfigured tunnel and Rules.
//! respect-rules follows the live controller mode, including PATCH updates.
use super::{parse_profile, RuntimeInjection};
use rclash_core::config::{CoreEngine, DnsStrategy};
use rclash_core::CoreError;
use serde_yaml_ng::{Mapping, Value};

/// IP literals avoid a bootstrapping dependency on the proxied resolver.
/// Do not assume geosite.dat exists or reference a profile-specific group.
pub const RULES_YAML: &str = r#"enable: true
enhanced-mode: fake-ip
respect-rules: true
prefer-h3: false
default-nameserver: [https://223.5.5.5/dns-query]
proxy-server-nameserver: [https://223.5.5.5/dns-query]
direct-nameserver: [https://223.5.5.5/dns-query]
nameserver: [https://1.1.1.1/dns-query]
nameserver-policy:
  '+.cn': [https://223.5.5.5/dns-query]
fake-ip-filter: ['+.lan', '+.local', 'localhost', 'dns.msftncsi.com', 'www.msftconnecttest.com']
"#;

const SNIFFER: &str = r#"enable: true
force-dns-mapping: true
parse-pure-ip: true
override-destination: false
skip-domain: ['+.lan', '+.local']
sniff:
  HTTP: {ports: [80, 8080]}
  TLS: {ports: [443, 8443]}
  QUIC: {ports: [443, 8443]}
"#;

pub fn supported(engine: CoreEngine) -> bool {
    matches!(engine, CoreEngine::Concord | CoreEngine::Mihomo)
}

fn invalid(message: &str) -> CoreError {
    CoreError::Validation(format!("DNS: {message}"))
}

fn servers<'a>(doc: &'a Value, key: &str) -> Result<&'a Vec<Value>, CoreError> {
    doc.get(key)
        .and_then(Value::as_sequence)
        .filter(|list| {
            !list.is_empty()
                && list
                    .iter()
                    .all(|item| item.as_str().is_some_and(|s| !s.trim().is_empty()))
        })
        .ok_or_else(|| invalid(&format!("{key} requires at least one server")))
}

fn bootstrap_ip(text: &str) -> bool {
    if text == "system"
        || text.parse::<std::net::IpAddr>().is_ok()
        || text.parse::<std::net::SocketAddr>().is_ok()
    {
        return true;
    }
    url::Url::parse(text)
        .ok()
        .and_then(|url| {
            url.host_str().map(|host| {
                host.trim_matches(['[', ']'])
                    .parse::<std::net::IpAddr>()
                    .is_ok()
            })
        })
        .unwrap_or(false)
}

fn encrypted_bootstrap() -> Value {
    Value::Sequence(vec!["https://223.5.5.5/dns-query".into()])
}

fn policy(inj: &RuntimeInjection) -> Result<Value, CoreError> {
    if !supported(inj.engine) {
        return Err(CoreError::Unsupported(
            "Managed DNS requires Concord or Mihomo".into(),
        ));
    }
    let raw = match inj.dns.strategy {
        DnsStrategy::Rules | DnsStrategy::Follow => RULES_YAML,
        DnsStrategy::Custom => &inj.dns.custom_yaml,
    };
    let mut dns = parse_profile(raw)?;
    if let Some(inner) = dns.get("dns") {
        dns = inner.clone();
    }
    if !dns.is_mapping() {
        return Err(invalid("expected a DNS mapping"));
    }
    servers(&dns, "nameserver")?;
    if dns.get("respect-rules").and_then(Value::as_bool) == Some(true)
        || dns.get("proxy-server-nameserver-policy").is_some()
    {
        servers(&dns, "proxy-server-nameserver")?;
    }
    if dns.get("default-nameserver").is_none() {
        dns["default-nameserver"] = encrypted_bootstrap();
    }
    if !servers(&dns, "default-nameserver")?
        .iter()
        .all(|ns| ns.as_str().is_some_and(bootstrap_ip))
    {
        return Err(invalid("default-nameserver requires IP literals or system"));
    }
    dns["enable"] = Value::Bool(true);
    let ipv6 = inj.ipv6 && dns.get("ipv6").and_then(Value::as_bool) != Some(false);
    dns["ipv6"] = Value::Bool(ipv6);
    if ipv6
        && dns.get("enhanced-mode").and_then(Value::as_str) == Some("fake-ip")
        && dns.get("fake-ip-range6").is_none()
    {
        dns["fake-ip-range6"] = Value::String("fdfe:dcba:9876::1/64".into());
    } else if !ipv6 {
        dns.as_mapping_mut()
            .unwrap()
            .remove(Value::String("fake-ip-range6".into()));
    }
    Ok(dns)
}

pub fn validate(inj: &RuntimeInjection) -> Result<(), CoreError> {
    if inj.dns.strategy != DnsStrategy::Follow {
        policy(inj)?;
    }
    Ok(())
}

pub(super) fn apply(root: &mut Mapping, inj: &RuntimeInjection) -> Result<(), CoreError> {
    let follow = inj.dns.strategy == DnsStrategy::Follow;
    let tun_on = inj.tun_enable == Some(true);
    // The mobile VPN descriptor is attached separately, with tun.enable=false.
    let vpn = tun_on
        || (cfg!(any(target_os = "android", target_os = "ios")) && inj.tun_enable == Some(false));
    if follow && !vpn {
        return Ok(());
    }
    let use_defaults = follow
        && supported(inj.engine)
        && root
            .get("dns")
            .and_then(Value::as_mapping)
            .is_none_or(|dns| dns.keys().all(|key| key.as_str() == Some("enable")));
    if !follow || use_defaults {
        // Replace competing upstreams only when the user selects a managed policy.
        root.insert("dns".into(), policy(inj)?);
    } else {
        let dns = root.entry("dns".into()).or_insert(Value::Null);
        if !dns.is_mapping() {
            *dns = Value::Mapping(Mapping::new());
        }
        dns["enable"] = true.into();
        let dns = dns.as_mapping_mut().unwrap();
        dns.entry("enhanced-mode".into())
            .or_insert("fake-ip".into());
        dns.entry("nameserver".into())
            .or_insert_with(encrypted_bootstrap);
        if supported(inj.engine) {
            dns.entry("default-nameserver".into())
                .or_insert_with(encrypted_bootstrap);
        }
    }
    if tun_on {
        let tun = root.get_mut("tun").unwrap();
        let strict = !follow && inj.dns.strict_route;
        if strict || (use_defaults && tun.get("strict-route").is_none()) {
            tun["strict-route"] = true.into();
        }
        if strict && inj.engine == CoreEngine::Mihomo {
            tun["dns-mode"] = "hijack".into();
        }
        if strict || tun.get("dns-hijack").is_none() {
            // Keep additional interception ports. Mihomo needs an explicit TCP rule.
            let mut entries = tun["dns-hijack"].as_sequence().cloned().unwrap_or_default();
            let destinations: &[&str] = if inj.engine == CoreEngine::Mihomo {
                &["any:53", "tcp://any:53"]
            } else {
                &["any:53"]
            };
            for &dest in destinations {
                if !entries.iter().any(|item| item.as_str() == Some(dest)) {
                    entries.push(dest.into());
                }
            }
            tun["dns-hijack"] = Value::Sequence(entries);
        }
    }
    if !follow && inj.dns.sniffer {
        root.insert("sniffer".into(), parse_profile(SNIFFER)?);
    }
    Ok(())
}

// Resolver policies may contain one server or a list per domain. Never
// include the offending value in diagnostics because it may contain a token.
fn risky_upstream(value: &Value) -> bool {
    match value {
        Value::String(server) => !["https://", "tls://", "quic://"]
            .iter()
            .any(|prefix| server.starts_with(*prefix)),
        Value::Sequence(values) => values.iter().any(risky_upstream),
        Value::Mapping(entries) => entries.values().any(risky_upstream),
        _ => true,
    }
}

/// Report only fixed labels. Resolver URLs and profiles can contain credentials.
pub fn warnings(raw: &str, engine: CoreEngine, zh: bool) -> Result<Vec<&'static str>, CoreError> {
    let doc = parse_profile(raw)?;
    let dns = &doc["dns"];
    let tun = &doc["tun"];
    let mut issues = vec![];
    if dns["enable"].as_bool() != Some(true) {
        issues.push(if zh {
            "未启用内核 DNS"
        } else {
            "Core DNS is disabled"
        });
    }
    if dns["respect-rules"].as_bool() != Some(true) {
        issues.push(if zh {
            "DNS 连接未启用规则路由"
        } else {
            "DNS routing rules are disabled"
        });
    }
    if [
        "nameserver",
        "proxy-server-nameserver",
        "direct-nameserver",
        "default-nameserver",
        "fallback",
        "nameserver-policy",
        "proxy-server-nameserver-policy",
    ]
    .iter()
    .any(|key| dns.get(*key).is_some_and(risky_upstream))
        || dns["append-system"].as_bool() == Some(true)
    {
        issues.push(if zh {
            "检测到明文、系统或未知 DNS 上游"
        } else {
            "Plaintext, system or unknown resolver found"
        });
    }
    if dns["fallback"].as_sequence().is_some_and(|v| !v.is_empty())
        && dns["fallback-lazy-query"].as_bool() != Some(true)
    {
        issues.push(if zh {
            "备用 DNS 可能并发查询"
        } else {
            "Fallback may send parallel queries"
        });
    }
    if tun["enable"].as_bool() == Some(true) {
        if tun["auto-route"].as_bool() == Some(false) {
            issues.push(if zh {
                "TUN 自动路由已关闭，请核对手动路由"
            } else {
                "TUN auto-routing is off. Check manual routes"
            });
        }
        if tun["strict-route"].as_bool() != Some(true)
            && !(cfg!(target_os = "macos") && engine == CoreEngine::Concord)
        {
            issues.push(if zh {
                "TUN 未启用严格路由"
            } else {
                "TUN strict routing is off"
            });
        }
        if !tun["dns-hijack"].as_sequence().is_some_and(|v| {
            let mut udp = false;
            let mut tcp = false;
            for entry in v.iter().filter_map(Value::as_str) {
                match entry {
                    "any:53" | "0.0.0.0:53" | "udp://any:53" | "udp://0.0.0.0:53" => udp = true,
                    "tcp://any:53" | "tcp://0.0.0.0:53" => tcp = true,
                    _ => {}
                }
            }
            if engine == CoreEngine::Mihomo {
                udp && tcp
            } else {
                udp || tcp
            }
        }) {
            issues.push(if zh {
                "请检查 TUN 对 UDP/TCP 53 的接管范围"
            } else {
                "Check UDP/TCP port 53 interception"
            });
        }
    }
    if doc["ipv6"].as_bool() == Some(true)
        && (dns["ipv6"].as_bool() != Some(true)
            || (dns["enhanced-mode"].as_str() == Some("fake-ip")
                && dns["fake-ip-range6"].as_str().is_none()))
    {
        issues.push(if zh {
            "IPv6 与 DNS 配置不一致"
        } else {
            "Check IPv6 DNS settings"
        });
    }
    Ok(issues)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::override_pipeline::inject_runtime_params;
    use rclash_core::{config::Preferences, models::RoutingMode};

    #[test]
    fn follow_preserves_dns_and_managed_policy_removes_competing_upstreams() {
        let original=parse_profile("dns: {enable: false, append-system: true, fallback: [8.8.8.8], nameserver: [192.0.2.1]}\ntun: {strict-route: false, dns-hijack: [192.0.2.2:53]}").unwrap();
        let mut inj = RuntimeInjection::managed(&Preferences::default(), false);
        let mut doc = original.clone();
        inject_runtime_params(&mut doc, &inj).unwrap();
        assert_eq!(doc["dns"], original["dns"]);
        inj.dns.strategy = DnsStrategy::Rules;
        inj.ipv6 = true;
        for engine in [CoreEngine::Concord, CoreEngine::Mihomo] {
            inj.engine = engine;
            for mode in RoutingMode::ALL {
                inj.routing_mode = Some(mode);
                inject_runtime_params(&mut doc, &inj).unwrap();
                assert_eq!(doc["dns"]["respect-rules"].as_bool(), Some(true));
                assert!(doc["dns"]["fallback"].is_null());
                assert!(doc["dns"]["append-system"].is_null());
                assert!(doc["dns"]["fake-ip-range6"].is_string());
            }
        }
        inj.tun_enable = Some(true);
        inj.ipv6 = false;
        inject_runtime_params(&mut doc, &inj).unwrap();
        assert_eq!(doc["tun"]["strict-route"].as_bool(), Some(true));
        assert_eq!(doc["tun"]["dns-hijack"][2].as_str(), Some("tcp://any:53"));
        inj.dns.strict_route = false;
        let mut doc = original.clone();
        inject_runtime_params(&mut doc, &inj).unwrap();
        assert_eq!(doc["tun"]["strict-route"].as_bool(), Some(false));
        assert_eq!(doc["tun"]["dns-hijack"], original["tun"]["dns-hijack"]);
        assert!(doc["dns"]["fake-ip-range6"].is_null());
        inj.dns.strict_route = true;
        let mut empty = parse_profile("rules: []").unwrap();
        inject_runtime_params(&mut empty, &inj).unwrap();
        assert_eq!(empty["tun"]["strict-route"].as_bool(), Some(true));
        assert_eq!(empty["tun"]["dns-hijack"][0].as_str(), Some("any:53"));
    }

    #[test]
    fn follow_tunnel_uses_encrypted_defaults_but_keeps_explicit_resolvers() {
        let mut inj = RuntimeInjection::managed(&Preferences::default(), true);
        for engine in [CoreEngine::Concord, CoreEngine::Mihomo] {
            inj.engine = engine;
            let mut doc = parse_profile("rules: []").unwrap();
            inject_runtime_params(&mut doc, &inj).unwrap();
            assert_eq!(doc["dns"]["respect-rules"].as_bool(), Some(true));
            let raw = serde_yaml_ng::to_string(&doc).unwrap();
            assert!(warnings(&raw, engine, true).unwrap().is_empty());

            let mut doc = parse_profile(
                "dns: {nameserver: [system]}\ntun: {strict-route: false, dns-hijack: [any:53]}",
            )
            .unwrap();
            inject_runtime_params(&mut doc, &inj).unwrap();
            assert_eq!(doc["dns"]["nameserver"][0].as_str(), Some("system"));
            assert_eq!(doc["tun"]["strict-route"].as_bool(), Some(false));
            let raw = serde_yaml_ng::to_string(&doc).unwrap();
            let issues = warnings(&raw, engine, true).unwrap().join(" ");
            assert!(issues.contains("明文"));
            assert_eq!(issues.contains("UDP/TCP"), engine == CoreEngine::Mihomo);
        }
    }

    #[test]
    fn diagnostics_do_not_disclose_upstream_tokens() {
        let issues=warnings("dns:\n  nameserver: [https://example.org/private-token, 1.1.1.1]\n  append-system: true\ntun: {enable: true}",CoreEngine::Concord,true).unwrap();
        assert!(issues.iter().any(|s| s.contains("明文")));
        assert!(!issues.join(" ").contains("private-token"));
    }

    #[test]
    fn diagnostics_cover_scalar_and_list_policy_overrides() {
        let raw = format!(
            "dns:\n{}",
            RULES_YAML
                .lines()
                .map(|line| format!("  {line}\n"))
                .collect::<String>()
        );
        assert!(warnings(&raw, CoreEngine::Concord, false)
            .unwrap()
            .is_empty());
        for entry in ["system", "[https://example.org/private-token, 192.0.2.1]"] {
            let changed =
                format!("{raw}  proxy-server-nameserver-policy:\n    '+.example.org': {entry}\n");
            let warnings = warnings(&changed, CoreEngine::Concord, false).unwrap();
            assert_eq!(warnings.len(), 1);
            assert!(warnings[0].contains("Plaintext"));
            assert!(!warnings[0].contains("private-token"));
        }
    }

    #[test]
    fn reject_invalid_bootstrap_and_unsupported_engines() {
        let mut inj = RuntimeInjection::managed(&Preferences::default(), false);
        inj.dns.strategy = DnsStrategy::Custom;
        for raw in [
            "nameserver: [1.1.1.1]\nrespect-rules: true",
            "nameserver: [1.1.1.1]\ndefault-nameserver: [dns.example.org]",
            "dns: {nameserver: []}",
        ] {
            inj.dns.custom_yaml = raw.into();
            assert!(validate(&inj).is_err());
        }
        inj.dns.custom_yaml = RULES_YAML.to_string();
        assert!(validate(&inj).is_ok());
        for engine in [CoreEngine::Meow, CoreEngine::ClashRs] {
            inj.engine = engine;
            assert!(validate(&inj).is_err());
        }
    }
}
