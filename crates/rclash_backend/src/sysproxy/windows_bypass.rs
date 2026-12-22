use rclash_core::config::default_sysproxy_bypass;
use std::collections::HashSet;
use std::net::Ipv4Addr;

/// Only transform the live ProxyOverride. Keep preferences and the recovery
/// snapshot in their original form so a later edit or restore is lossless.
pub(super) fn merge(configured: &[String], original: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    let mut add = |rule: String| {
        if seen.insert(rule.to_ascii_lowercase()) {
            result.push(rule);
        }
    };
    for rule in original.iter().chain(configured).flat_map(|s| s.split(';')) {
        let rule = rule.trim();
        if !rule.is_empty() {
            expand_ipv4(rule, &mut add);
        }
    }
    // Existing installations have the shared defaults saved in preferences.
    // A custom list can opt out of these extra Windows shortcuts.
    if configured == default_sysproxy_bypass() {
        add("127.*".into());
        add("<local>".into());
    }
    result
}

fn expand_ipv4(rule: &str, add: &mut impl FnMut(String)) {
    let cidr = rule
        .split_once('/')
        .and_then(|(ip, bits)| Some((ip.parse::<Ipv4Addr>().ok()?, bits.parse::<u8>().ok()?)));
    let Some((ip, bits @ 0..=32)) = cidr else {
        add(rule.to_owned());
        return;
    };

    // Enumerate just the partially covered octet (at most 256 entries).
    // /0 uses 0.* through 255.* because "*" would also bypass every hostname.
    let mut octets = ip.octets();
    let index = usize::from(bits.saturating_sub(1) / 8);
    let count = 1u16 << ((index + 1) * 8 - usize::from(bits));
    let first = u16::from(octets[index]) & !(count - 1);
    for value in first..first + count {
        octets[index] = value as u8;
        let [a, b, c, d] = octets;
        add(match index {
            0 => format!("{a}.*"),
            1 => format!("{a}.{b}.*"),
            2 => format!("{a}.{b}.{c}.*"),
            _ => format!("{a}.{b}.{c}.{d}"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_preserve_existing_exceptions_and_expand_private_networks() {
        let original = ["*.ts.net", "100.*", " <LOCAL> ", "192.168.*", "10.*"].map(String::from);
        let rules = merge(&default_sysproxy_bypass(), &original);
        for rule in [
            "*.ts.net",
            "100.*",
            "<local>",
            "127.*",
            "192.168.*",
            "10.*",
            "::1",
        ] {
            assert_eq!(
                rules
                    .iter()
                    .filter(|s| s.eq_ignore_ascii_case(rule))
                    .count(),
                1
            );
        }
        for n in 16..=31 {
            assert!(rules.contains(&format!("172.{n}.*")));
        }
        assert!(!rules.iter().any(|s| s.contains('/') || s == "172.*"));
        assert!(!rules.iter().any(|s| s == "172.15.*" || s == "172.32.*"));
        let clean = merge(&default_sysproxy_bypass(), &[]);
        assert!(clean.iter().any(|s| s == "<local>"));
        assert!(!clean.iter().any(|s| s == "100.*"));
    }

    #[test]
    fn user_networks_round_down_host_bits_without_widening_the_range() {
        let rules = merge(&["100.77.1.1/10".into()], &[]);
        assert_eq!(rules.len(), 64);
        assert_eq!(rules[0], "100.64.*");
        assert_eq!(rules[63], "100.127.*");
        let rules = merge(&["10.2.5.7/23; 192.0.2.9/31;192.0.2.10/32".into()], &[]);
        assert_eq!(
            rules,
            [
                "10.2.4.*",
                "10.2.5.*",
                "192.0.2.8",
                "192.0.2.9",
                "192.0.2.10"
            ]
        );
        let rules = merge(&["0.0.0.0/0".into()], &[]);
        assert_eq!(rules.len(), 256);
        assert_eq!(rules[0], "0.*");
        assert_eq!(rules[255], "255.*");
    }

    #[test]
    fn non_ipv4_patterns_survive_and_duplicates_keep_first_spelling() {
        let original = [" *.Corp ; ;*.corp ", "127.0.0.0/8"].map(String::from);
        let custom = ["127.*", "10.0.0.0/33", "fd00::/8", "<-loopback>"].map(String::from);
        assert_eq!(
            merge(&custom, &original),
            ["*.Corp", "127.*", "10.0.0.0/33", "fd00::/8", "<-loopback>"]
        );
    }
}
