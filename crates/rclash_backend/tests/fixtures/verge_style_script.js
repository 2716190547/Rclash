// Synthetic 420+ line Clash Verge Rev compatible Script.js golden fixture
// Exercises: main(config, profileName), console.log, structuredClone, atob/btoa,
// region proxy-group builders, DNS/sniffer injection, rule-providers, and rules prepending.

const REGION_GROUPS = [
  {
    name: "🇭🇰 Hong Kong",
    pattern: /hk|hong\s*kong|香港|深港|hkbn|hkt/i,
    type: "url-test",
    interval: 300,
    tolerance: 50,
  },
  {
    name: "🇯🇵 Japan",
    pattern: /jp|japan|tokyo|osaka|日本|东京|大阪/i,
    type: "url-test",
    interval: 300,
    tolerance: 50,
  },
  {
    name: "🇸🇬 Singapore",
    pattern: /sg|singapore|狮城|新加坡/i,
    type: "url-test",
    interval: 300,
    tolerance: 50,
  },
  {
    name: "🇺🇸 United States",
    pattern: /us|usa|america|united\s*states|美国|洛杉矶|硅谷|圣何塞/i,
    type: "url-test",
    interval: 300,
    tolerance: 80,
  },
  {
    name: "🇹🇼 Taiwan",
    pattern: /tw|taiwan|taipei|台湾|台北/i,
    type: "url-test",
    interval: 300,
    tolerance: 60,
  },
  {
    name: "🇰🇷 Korea",
    pattern: /kr|korea|seoul|韩国|首尔/i,
    type: "url-test",
    interval: 300,
    tolerance: 60,
  },
  {
    name: "🇪🇺 Europe",
    pattern: /uk|de|fr|nl|gb|germany|london|frankfurt|欧洲|英国|德国|法国|荷兰/i,
    type: "url-test",
    interval: 300,
    tolerance: 100,
  },
];

const DEFAULT_TEST_URL = "https://www.gstatic.com/generate_204";

const EXTRA_DIRECT_DOMAINS = [
  "localhost",
  "local.lan",
  "127.0.0.1",
  "ntp.aliyun.com",
  "time.apple.com",
  "time.windows.com",
  "captive.apple.com",
  "connectivitycheck.gstatic.com",
  "msftconnecttest.com",
  "swscan.apple.com",
  "mesu.apple.com",
  "updates.cdn-apple.com",
  "xp.apple.com",
  "guzzoni.apple.com",
  "configuration.apple.com",
  "itunes.apple.com",
  "apps.apple.com",
  "mzstatic.com",
  "icloud.com",
  "icloud-content.com",
  "cdn-apple.com",
  "apple-cloudkit.com",
  "push.apple.com",
  "weixin.qq.com",
  "wx.qq.com",
  "res.wx.qq.com",
  "dns.weixin.qq.com",
  "mp.weixin.qq.com",
  "alipay.com",
  "alipayobjects.com",
  "taobao.com",
  "tmall.com",
  "alicdn.com",
  "jd.com",
  "360buyimg.com",
  "bilibili.com",
  "hdslb.com",
  "bilivideo.com",
  "zhihu.com",
  "zhimg.com",
  "baidu.com",
  "bdstatic.com",
  "163.com",
  "126.net",
  "netease.com",
  "mi.com",
  "xiaomi.com",
  "miwifi.com",
  "huawei.com",
  "hicloud.com",
  "byteoversea.com",
  "douyin.com",
  "toutiao.com",
  "feishu.cn",
  "larksuite.com",
  "dingtalk.com",
  "wps.cn",
  "kdocs.cn",
];

const EXTRA_PROXY_DOMAINS = [
  "github.com",
  "githubusercontent.com",
  "githubassets.com",
  "github.io",
  "gitlab.com",
  "crates.io",
  "static.crates.io",
  "rust-lang.org",
  "docs.rs",
  "npmjs.org",
  "registry.npmjs.org",
  "pypi.org",
  "files.pythonhosted.org",
  "huggingface.co",
  "openai.com",
  "chatgpt.com",
  "oaistatic.com",
  "oaiusercontent.com",
  "anthropic.com",
  "claude.ai",
  "googleapis.com",
  "googleusercontent.com",
  "gstatic.com",
  "google.com",
  "youtube.com",
  "googlevideo.com",
  "ytimg.com",
  "ggpht.com",
  "twitter.com",
  "x.com",
  "twimg.com",
  "t.co",
  "telegram.org",
  "t.me",
  "tdesktop.com",
  "discord.com",
  "discordapp.com",
  "discord.gg",
  "cloudflare.com",
  "cloudflareinsights.com",
  "workers.dev",
  "pages.dev",
  "vercel.com",
  "vercel.app",
  "netlify.app",
  "docker.com",
  "docker.io",
  "gcr.io",
  "ghcr.io",
  "quay.io",
  "k8s.io",
  "stackoverflow.com",
  "stackexchange.com",
  "medium.com",
  "substack.com",
  "notion.so",
  "figma.com",
  "linear.app",
  "slack.com",
  "zoom.us",
  "dropbox.com",
  "spotify.com",
  "scdn.co",
  "netflix.com",
  "nflxvideo.net",
  "nflximg.net",
  "reddit.com",
  "redd.it",
  "redditmedia.com",
  "wikipedia.org",
  "wikimedia.org",
  "arxiv.org",
  "scholar.google.com",
  "brew.sh",
  "formulae.brew.sh",
  "archlinux.org",
  "ubuntu.com",
  "debian.org",
];

const EXTRA_AI_DOMAINS = [
  "openai.com",
  "chatgpt.com",
  "oaistatic.com",
  "oaiusercontent.com",
  "anthropic.com",
  "claude.ai",
  "generativelanguage.googleapis.com",
  "ai.google.dev",
  "aistudio.google.com",
  "gemini.google.com",
  "bard.google.com",
  "copilot.microsoft.com",
  "perplexity.ai",
  "mistral.ai",
  "groq.com",
  "together.ai",
  "cohere.ai",
  "cursor.sh",
  "cursor.com",
  "windsurf.com",
  "codeium.com",
];

const EXTRA_REJECT_DOMAINS = [
  "doubleclick.net",
  "googlesyndication.com",
  "googleadservices.com",
  "adservice.google.com",
  "analytics.google.com",
  "ads.facebook.com",
  "pixel.facebook.com",
  "adnxs.com",
  "criteo.com",
  "outbrain.com",
  "taboola.com",
  "scorecardresearch.com",
  "quantserve.com",
  "hotjar.com",
  "mixpanel.com",
  "segment.io",
  "sentry.io",
  "bugsnag.com",
  "crashlytics.com",
  "app-measurement.com",
  "umeng.com",
  "cnzz.com",
  "51.la",
  "tanx.com",
  "alimama.com",
  "baidustatic.com",
  "pos.baidu.com",
  "cpro.baidu.com",
  "dup.baidustatic.com",
];

const CUSTOM_RULE_PROVIDERS = {
  reject: {
    type: "http",
    behavior: "domain",
    url: "https://cdn.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/reject.txt",
    path: "./ruleset/reject.yaml",
    interval: 86400,
  },
  icloud: {
    type: "http",
    behavior: "domain",
    url: "https://cdn.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/icloud.txt",
    path: "./ruleset/icloud.yaml",
    interval: 86400,
  },
  apple: {
    type: "http",
    behavior: "domain",
    url: "https://cdn.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/apple.txt",
    path: "./ruleset/apple.yaml",
    interval: 86400,
  },
  google: {
    type: "http",
    behavior: "domain",
    url: "https://cdn.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/google.txt",
    path: "./ruleset/google.yaml",
    interval: 86400,
  },
  proxy: {
    type: "http",
    behavior: "domain",
    url: "https://cdn.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/proxy.txt",
    path: "./ruleset/proxy.yaml",
    interval: 86400,
  },
  direct: {
    type: "http",
    behavior: "domain",
    url: "https://cdn.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/direct.txt",
    path: "./ruleset/direct.yaml",
    interval: 86400,
  },
  cncidr: {
    type: "http",
    behavior: "ipcidr",
    url: "https://cdn.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/cncidr.txt",
    path: "./ruleset/cncidr.yaml",
    interval: 86400,
  },
  lancidr: {
    type: "http",
    behavior: "ipcidr",
    url: "https://cdn.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/lancidr.txt",
    path: "./ruleset/lancidr.yaml",
    interval: 86400,
  },
};

function sanitizeProxies(proxies) {
  if (!Array.isArray(proxies)) {
    return [];
  }
  return proxies.filter((p) => p && typeof p.name === "string" && p.name.trim().length > 0);
}

function buildRegionGroups(proxies) {
  const created = [];
  const usedNames = new Set();

  for (const spec of REGION_GROUPS) {
    const matched = proxies
      .filter((p) => spec.pattern.test(p.name))
      .map((p) => p.name);
    if (matched.length > 0) {
      created.push({
        name: spec.name,
        type: spec.type,
        url: DEFAULT_TEST_URL,
        interval: spec.interval,
        tolerance: spec.tolerance,
        proxies: matched,
      });
      usedNames.add(spec.name);
    }
  }

  return { created, usedNames };
}

function buildCoreGroups(allProxyNames, regionGroupNames) {
  const selectorCandidates = [...regionGroupNames, ...allProxyNames, "DIRECT"];
  const aiCandidates = [...regionGroupNames, ...allProxyNames].filter(
    (n) => !/hk|hong\s*kong|香港/i.test(n)
  );
  const effectiveAi = aiCandidates.length > 0 ? aiCandidates : ["Proxy", "DIRECT"];

  return [
    {
      name: "🚀 Proxy",
      type: "select",
      proxies: ["⚡ Auto", ...selectorCandidates],
    },
    {
      name: "⚡ Auto",
      type: "url-test",
      url: DEFAULT_TEST_URL,
      interval: 300,
      tolerance: 50,
      proxies: allProxyNames.length > 0 ? allProxyNames : ["DIRECT"],
    },
    {
      name: "🤖 AI Services",
      type: "select",
      proxies: effectiveAi,
    },
    {
      name: "🍎 Apple",
      type: "select",
      proxies: ["DIRECT", "🚀 Proxy", ...regionGroupNames],
    },
    {
      name: "🛑 AdBlock",
      type: "select",
      proxies: ["REJECT", "DIRECT"],
    },
    {
      name: "🐟 Final",
      type: "select",
      proxies: ["🚀 Proxy", "DIRECT"],
    },
  ];
}

function buildDnsConfig() {
  return {
    enable: true,
    listen: "0.0.0.0:1053",
    ipv6: false,
    "enhanced-mode": "fake-ip",
    "fake-ip-range": "198.18.0.1/16",
    "fake-ip-filter": [
      "*.lan",
      "*.local",
      "localhost.ptlogin2.qq.com",
      "+.srv.nintendo.net",
      "+.stun.playstation.net",
      "xbox.*.microsoft.com",
      "+.msftconnecttest.com",
      "+.msftncsi.com",
    ],
    "default-nameserver": ["223.5.5.5", "119.29.29.29"],
    nameserver: [
      "https://doh.pub/dns-query",
      "https://dns.alidns.com/dns-query",
    ],
    fallback: [
      "https://1.1.1.1/dns-query",
      "https://dns.google/dns-query",
    ],
    "fallback-filter": {
      geoip: true,
      "geoip-code": "CN",
      ipcidr: ["240.0.0.0/4"],
    },
  };
}

function buildSnifferConfig() {
  return {
    enable: true,
    "force-dns-mapping": true,
    "parse-pure-ip": true,
    sniff: {
      HTTP: {
        ports: [80, "8080-8880"],
        "override-destination": true,
      },
      TLS: {
        ports: [443, 8443],
      },
      QUIC: {
        ports: [443, 8443],
      },
    },
  };
}

function buildRulesList(existingRules) {
  const generated = [];

  for (const domain of EXTRA_REJECT_DOMAINS) {
    generated.push(`DOMAIN-SUFFIX,${domain},🛑 AdBlock`);
  }
  for (const domain of EXTRA_AI_DOMAINS) {
    generated.push(`DOMAIN-SUFFIX,${domain},🤖 AI Services`);
  }
  for (const domain of EXTRA_DIRECT_DOMAINS) {
    generated.push(`DOMAIN-SUFFIX,${domain},DIRECT`);
  }
  for (const domain of EXTRA_PROXY_DOMAINS) {
    generated.push(`DOMAIN-SUFFIX,${domain},🚀 Proxy`);
  }

  generated.push("RULE-SET,reject,🛑 AdBlock");
  generated.push("RULE-SET,icloud,🍎 Apple");
  generated.push("RULE-SET,apple,🍎 Apple");
  generated.push("RULE-SET,google,🚀 Proxy");
  generated.push("RULE-SET,proxy,🚀 Proxy");
  generated.push("RULE-SET,direct,DIRECT");
  generated.push("RULE-SET,lancidr,DIRECT,no-resolve");
  generated.push("RULE-SET,cncidr,DIRECT,no-resolve");
  generated.push("GEOIP,LAN,DIRECT,no-resolve");
  generated.push("GEOIP,CN,DIRECT,no-resolve");

  const base = Array.isArray(existingRules) ? existingRules : [];
  const filteredBase = base.filter((r) => typeof r === "string" && !r.startsWith("MATCH,"));
  return [...generated, ...filteredBase, "MATCH,🐟 Final"];
}

function main(config, profileName) {
  const working = structuredClone(config || {});
  const tag = btoa(profileName || "default");
  const decodedTag = atob(tag);
  console.log("Applying Clash Verge script override for profile:", decodedTag);

  const proxies = sanitizeProxies(working.proxies);
  const allProxyNames = proxies.map((p) => p.name);
  const { created: regionGroups } = buildRegionGroups(proxies);
  const regionNames = regionGroups.map((g) => g.name);
  const coreGroups = buildCoreGroups(allProxyNames, regionNames);

  working["proxy-groups"] = [...coreGroups, ...regionGroups];
  working.dns = buildDnsConfig();
  working.sniffer = buildSnifferConfig();

  const existingProviders = working["rule-providers"] || {};
  working["rule-providers"] = {
    ...existingProviders,
    ...CUSTOM_RULE_PROVIDERS,
  };

  working.rules = buildRulesList(working.rules);
  working["unified-delay"] = true;
  working["tcp-concurrent"] = true;
  working["find-process-mode"] = "strict";
  working["global-client-fingerprint"] = "chrome";

  console.log(
    "Generated groups:",
    working["proxy-groups"].length,
    "rules:",
    working.rules.length
  );
  return working;
}
