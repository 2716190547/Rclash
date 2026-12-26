use super::{
    failure, timeout, CoreError, Duration, HttpUrl, SubscriptionFetcher, SupportedLocale, TcpStream,
};
use std::net::{IpAddr, SocketAddr};
use std::sync::OnceLock;

// The host receives only the IDNA hostname. TLS, Host and redirects stay with the HTTP client.
type Resolver = fn(&str, bool) -> Vec<IpAddr>;
pub static RESOLVE: OnceLock<Resolver> = OnceLock::new();

fn allow_encrypted(url: &HttpUrl, options: SubscriptionFetcher) -> bool {
    let name = url.host.trim_end_matches('.');
    url.is_https
        && !options.redirected
        && name.contains('.')
        && name.parse::<IpAddr>().is_err()
        && ![
            ".local",
            ".localhost",
            ".internal",
            ".lan",
            ".home.arpa",
            ".onion",
            ".test",
            ".invalid",
        ]
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

async fn resolve(
    url: &HttpUrl,
    options: SubscriptionFetcher,
    resolver: Option<Resolver>,
) -> Result<Vec<IpAddr>, CoreError> {
    if let Ok(ip) = url.host.parse() {
        return Ok(vec![ip]);
    }
    let eligible = allow_encrypted(url, options);
    let encrypted = eligible && options.encrypted;
    if !encrypted {
        let lookup = tokio::net::lookup_host((url.host.as_str(), url.port));
        if let Ok(Ok(addresses)) = timeout(Duration::from_secs(4), lookup).await {
            let ips: Vec<_> = addresses.map(|addr| addr.ip()).collect();
            if !ips.is_empty() {
                return Ok(ips);
            }
        }
    }
    if let Some(resolver) = resolver {
        let host = url.host.clone();
        let lookup = tokio::task::spawn_blocking(move || resolver(&host, encrypted));
        if let Ok(Ok(ips)) = timeout(Duration::from_secs(6), lookup).await {
            if !ips.is_empty() {
                return Ok(ips);
            }
        }
    }
    let message = match (options.locale == SupportedLocale::ZhCn, encrypted) {
        (true, false) => "系统 DNS 无法解析订阅域名，请检查链接或切换网络后重试。",
        (true, true) => "阿里公共 DNS 无法解析订阅域名，请检查链接或切换网络后重试。",
        (false, false) => {
            "System DNS could not resolve the subscription host. Check the URL or switch networks."
        }
        (false, true) => {
            "AliDNS could not resolve the subscription host. Check the URL or switch networks."
        }
    };
    Err(CoreError::SubscriptionDns {
        message: message.into(),
        can_retry_encrypted: eligible && !encrypted,
    })
}

pub(super) async fn connect(
    url: &HttpUrl,
    options: SubscriptionFetcher,
) -> Result<TcpStream, CoreError> {
    let ips = resolve(url, options, RESOLVE.get().copied()).await?;
    // Give the other address family a chance on mobile networks with broken IPv6.
    let first_v6 = ips[0].is_ipv6();
    let (preferred, alternate): (Vec<_>, Vec<_>) = ips
        .into_iter()
        .map(|ip| SocketAddr::new(ip, url.port))
        .partition(|addr| addr.is_ipv6() == first_v6);
    let connect = async {
        if alternate.is_empty() {
            return TcpStream::connect(preferred.as_slice()).await;
        }
        let first = TcpStream::connect(preferred.as_slice());
        tokio::pin!(first);
        match timeout(Duration::from_millis(300), &mut first).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(_)) => return TcpStream::connect(alternate.as_slice()).await,
            Err(_) => {}
        }
        let second = TcpStream::connect(alternate.as_slice());
        tokio::pin!(second);
        tokio::select! {
            result = &mut first => match result { Ok(stream) => Ok(stream), Err(_) => second.await },
            result = &mut second => match result { Ok(stream) => Ok(stream), Err(_) => first.await },
        }
    };
    timeout(Duration::from_secs(8), connect)
        .await
        .map_err(|_| CoreError::Transport("TCP connection timed out".into()))?
        .map_err(|error| failure("TCP", &error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_retry_is_limited_to_the_original_https_host() {
        let mut options = SubscriptionFetcher::new();
        let url = HttpUrl::parse("https://sub.example.org/path?secret").unwrap();
        assert!(allow_encrypted(&url, options));
        for raw in [
            "http://sub.example.org/",
            "https://[::1]/",
            "https://127.0.0.1/",
            "https://intranet/",
            "https://router.local./",
            "https://host.home.arpa/",
        ] {
            assert!(!allow_encrypted(&HttpUrl::parse(raw).unwrap(), options));
        }
        options.redirected = true;
        assert!(!allow_encrypted(&url, options));
    }

    #[tokio::test]
    async fn manual_retry_sends_only_the_hostname_and_does_not_loop() {
        let options = SubscriptionFetcher {
            encrypted: true,
            locale: SupportedLocale::ZhCn,
            ..Default::default()
        };
        let url = HttpUrl::parse("https://sub.example.org:8443/private?token=secret").unwrap();
        let ips = resolve(
            &url,
            options,
            Some(|name, encrypted| {
                assert!(encrypted);
                assert_eq!(name, "sub.example.org");
                vec!["192.0.2.1".parse().unwrap()]
            }),
        )
        .await
        .unwrap();
        assert_eq!(ips[0].to_string(), "192.0.2.1");

        let error = resolve(&url, options, Some(|_, _| vec![]))
            .await
            .unwrap_err();
        assert!(matches!(
            &error,
            CoreError::SubscriptionDns {
                can_retry_encrypted: false,
                ..
            }
        ));
        let message = error.to_string();
        assert!(message.contains("DNS"));
        for value in [
            "sub.example.org",
            "secret",
            "private",
            "User-Agent",
            "Uncategorized",
        ] {
            assert!(!message.contains(value));
        }
    }

    #[tokio::test]
    async fn literal_address_skips_dns_and_preserves_the_port() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let url = HttpUrl::parse(&format!("https://{addr}/")).unwrap();
        assert_eq!(
            connect(&url, SubscriptionFetcher::new())
                .await
                .unwrap()
                .peer_addr()
                .unwrap(),
            addr
        );
    }
}
