//! Network Lookup & Address Utilities (`net-lookup`):
//! IPv4 int/hex/bin/rDNS, IPv4 range <-> CIDR, IPv6 ULA generator (RFC 4193),
//! MAC format & OUI vendor lookup, MIME type lookup, and TCP/UDP port reference.

use std::net::{Ipv4Addr, Ipv6Addr};

use rand::Rng;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

const OUI_VENDORS: &[(&str, &str)] = &[
    ("00:00:0C", "Cisco Systems"),
    ("00:0C:29", "VMware"),
    ("00:1A:11", "Google"),
    ("00:1B:21", "Intel Corporate"),
    ("00:1C:42", "Parallels"),
    ("00:25:90", "Super Micro Computer"),
    ("00:50:56", "VMware"),
    ("08:00:27", "Oracle VirtualBox"),
    ("14:DA:E9", "ASUSTek Computer"),
    ("18:E8:29", "Ubiquiti"),
    ("24:0A:C4", "Espressif (ESP32/ESP8266)"),
    ("28:CF:E9", "Apple"),
    ("3C:22:FB", "Apple"),
    ("52:54:00", "QEMU / KVM Virtual NIC"),
    ("74:83:C2", "Ubiquiti"),
    ("A4:83:E7", "Apple"),
    ("B8:27:EB", "Raspberry Pi Foundation"),
    ("C8:2A:14", "Apple"),
    ("D8:3A:DD", "Raspberry Pi Trading"),
    ("DC:A6:32", "Raspberry Pi Trading"),
    ("E4:5F:01", "Raspberry Pi Trading"),
    ("F0:18:98", "Apple"),
    ("FC:EC:DA", "Ubiquiti"),
    ("00:11:32", "Synology"),
    ("00:15:5D", "Microsoft Hyper-V"),
    ("00:16:3E", "Xen Virtual Machine"),
    ("00:E0:4C", "Realtek Semiconductor"),
    ("30:AE:A4", "Espressif"),
    ("AC:DE:48", "Private / IEEE Test"),
];

const MIME_TABLE: &[(&str, &str, &str)] = &[
    ("json", "application/json", "JSON data"),
    ("yaml", "application/yaml", "YAML document"),
    ("yml", "application/yaml", "YAML document"),
    ("toml", "application/toml", "TOML configuration"),
    ("xml", "application/xml", "XML document"),
    ("html", "text/html", "HTML document"),
    ("htm", "text/html", "HTML document"),
    ("css", "text/css", "Cascading Style Sheets"),
    ("js", "text/javascript", "JavaScript module/script"),
    ("mjs", "text/javascript", "ES Module JavaScript"),
    ("ts", "text/typescript", "TypeScript source"),
    ("wasm", "application/wasm", "WebAssembly binary"),
    ("txt", "text/plain", "Plain text"),
    ("md", "text/markdown", "Markdown document"),
    ("csv", "text/csv", "Comma-separated values"),
    ("tsv", "text/tab-separated-values", "Tab-separated values"),
    ("svg", "image/svg+xml", "Scalable Vector Graphics"),
    ("png", "image/png", "PNG raster image"),
    ("jpg", "image/jpeg", "JPEG image"),
    ("jpeg", "image/jpeg", "JPEG image"),
    ("webp", "image/webp", "WebP image"),
    ("avif", "image/avif", "AVIF image"),
    ("gif", "image/gif", "GIF image"),
    ("ico", "image/x-icon", "Favicon icon"),
    ("pdf", "application/pdf", "PDF document"),
    ("zip", "application/zip", "ZIP archive"),
    ("gz", "application/gzip", "Gzip compressed stream"),
    ("zst", "application/zstd", "Zstandard compressed stream"),
    ("br", "application/x-brotli", "Brotli compressed stream"),
    ("tar", "application/x-tar", "TAR archive"),
    ("mp4", "video/mp4", "MP4 video"),
    ("webm", "video/webm", "WebM video"),
    ("mp3", "audio/mpeg", "MP3 audio"),
    ("wav", "audio/wav", "WAV audio"),
    ("woff2", "font/woff2", "WOFF2 web font"),
    ("ttf", "font/ttf", "TrueType font"),
    ("pem", "application/x-pem-file", "PEM certificate/key"),
    ("p12", "application/x-pkcs12", "PKCS#12 bundle"),
    ("bin", "application/octet-stream", "Arbitrary binary stream"),
];

const PORT_TABLE: &[(u16, &str, &str, &str)] = &[
    (20, "TCP", "FTP-DATA", "File Transfer Protocol (Data)"),
    (21, "TCP", "FTP", "File Transfer Protocol (Control)"),
    (22, "TCP", "SSH", "Secure Shell / SFTP / SCP"),
    (23, "TCP", "Telnet", "Unencrypted remote terminal"),
    (25, "TCP", "SMTP", "Simple Mail Transfer Protocol"),
    (53, "TCP/UDP", "DNS", "Domain Name System"),
    (67, "UDP", "DHCP", "DHCP Server"),
    (68, "UDP", "DHCP", "DHCP Client"),
    (80, "TCP", "HTTP", "Hypertext Transfer Protocol"),
    (110, "TCP", "POP3", "Post Office Protocol v3"),
    (123, "UDP", "NTP", "Network Time Protocol"),
    (143, "TCP", "IMAP", "Internet Message Access Protocol"),
    (161, "UDP", "SNMP", "Simple Network Management Protocol"),
    (
        389,
        "TCP/UDP",
        "LDAP",
        "Lightweight Directory Access Protocol",
    ),
    (443, "TCP/UDP", "HTTPS", "HTTP over TLS / HTTP3 (QUIC)"),
    (465, "TCP", "SMTPS", "SMTP over implicit TLS"),
    (514, "UDP", "Syslog", "System Logging Protocol"),
    (587, "TCP", "SMTP", "SMTP Mail Submission (STARTTLS)"),
    (636, "TCP", "LDAPS", "LDAP over TLS"),
    (853, "TCP/UDP", "DoT/DoQ", "DNS over TLS / QUIC"),
    (993, "TCP", "IMAPS", "IMAP over TLS"),
    (995, "TCP", "POP3S", "POP3 over TLS"),
    (1433, "TCP", "MSSQL", "Microsoft SQL Server"),
    (1521, "TCP", "Oracle", "Oracle Database Listener"),
    (2049, "TCP/UDP", "NFS", "Network File System"),
    (2375, "TCP", "Docker", "Docker Engine API (unencrypted)"),
    (2376, "TCP", "Docker TLS", "Docker Engine API (TLS)"),
    (
        3000,
        "TCP",
        "Dev HTTP",
        "Common Node.js / Grafana dev server",
    ),
    (3306, "TCP", "MySQL", "MySQL / MariaDB"),
    (3389, "TCP/UDP", "RDP", "Microsoft Remote Desktop"),
    (5000, "TCP", "Registry", "Docker Registry / Flask dev"),
    (5432, "TCP", "PostgreSQL", "PostgreSQL Database"),
    (5672, "TCP", "AMQP", "RabbitMQ / AMQP"),
    (6379, "TCP", "Redis", "Redis / Valkey in-memory store"),
    (6443, "TCP", "Kubernetes", "Kubernetes API Server"),
    (8000, "TCP", "HTTP-Alt", "Common web dev / Django / Uvicorn"),
    (8080, "TCP", "HTTP-Proxy", "Alternate HTTP / reverse proxy"),
    (8443, "TCP", "HTTPS-Alt", "Alternate HTTPS"),
    (9000, "TCP", "MinIO/PHP", "MinIO S3 / PHP-FPM / SonarQube"),
    (9090, "TCP", "Prometheus", "Prometheus metrics UI"),
    (
        9200,
        "TCP",
        "Elasticsearch",
        "Elasticsearch / OpenSearch HTTP",
    ),
    (11211, "TCP/UDP", "Memcached", "Memcached cache server"),
    (27017, "TCP", "MongoDB", "MongoDB Database"),
    (51820, "UDP", "WireGuard", "WireGuard VPN tunnel"),
];

/// Network utility toolbox for IPv4/IPv6 representations, range-to-CIDR, IPv6 ULA,
/// MAC/OUI vendor lookup, MIME types, and common TCP/UDP ports.
pub struct NetLookupTool;

impl Tool for NetLookupTool {
    fn id(&self) -> &'static str {
        "net-lookup"
    }

    fn name(&self) -> &'static str {
        "Network / MAC / MIME / Port Lookup"
    }

    fn summary(&self) -> &'static str {
        "Convert IPv4 int/hex/bin, compute IP range -> CIDR, generate IPv6 ULA, or lookup MAC OUI, MIME & ports"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["mac-lookup", "mime", "ports", "ipv6-ula", "ip-range"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "ip", "ipv4", "ipv6", "ula", "cidr", "range", "mac", "oui", "mime", "port",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Lookup Mode",
            "Choose address conversion or offline reference lookup",
            vec![
                "ipv4-convert",
                "ip-range-cidr",
                "ipv6-ula",
                "mac-lookup",
                "mime-lookup",
                "port-lookup",
            ],
            "ipv4-convert",
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("192.168.1.42"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_to_text().unwrap_or_default();
        let trimmed = raw.trim();
        let mode = options.get_str("mode", "ipv4-convert");

        match mode {
            "ipv4-convert" => ipv4_convert(trimmed),
            "ip-range-cidr" => ip_range_to_cidr(trimmed),
            "ipv6-ula" => generate_ipv6_ula(trimmed),
            "mac-lookup" => mac_lookup(trimmed),
            "mime-lookup" => mime_lookup(trimmed),
            "port-lookup" => port_lookup(trimmed),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn ipv4_convert(raw: &str) -> ToolResult<ToolOutput> {
    if raw.is_empty() {
        return Err(ToolError::InvalidInput(
            "expected IPv4 dotted quad (e.g. `192.168.1.1`), 32-bit decimal, or `0x...` hex — or switch `mode` to `ipv6-ula`, `mime-lookup`, or `port-lookup`"
                .to_owned(),
        ));
    }
    let ip: Ipv4Addr = if let Ok(addr) = raw.parse::<Ipv4Addr>() {
        addr
    } else if let Some(hex_str) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        let n = u32::from_str_radix(hex_str, 16)
            .map_err(|_| ToolError::InvalidInput(format!("invalid hex IPv4 `{raw}`")))?;
        Ipv4Addr::from(n)
    } else if let Ok(n) = raw.parse::<u32>() {
        Ipv4Addr::from(n)
    } else {
        return Err(ToolError::InvalidInput(format!(
            "expected IPv4 dotted quad, 32-bit decimal, or `0x...` hex (got `{raw}`)"
        )));
    };

    let n = u32::from(ip);
    let oct = ip.octets();
    let binary = format!(
        "{:08b}.{:08b}.{:08b}.{:08b}",
        oct[0], oct[1], oct[2], oct[3]
    );
    let hex_dotted = format!(
        "{:02x}.{:02x}.{:02x}.{:02x}",
        oct[0], oct[1], oct[2], oct[3]
    );
    let ipv6_mapped = format!("::ffff:{ip}");
    let ipv6_6to4 = format!(
        "2002:{:02x}{:02x}:{:02x}{:02x}::",
        oct[0], oct[1], oct[2], oct[3]
    );
    let rdns = format!("{}.{}.{}.{}.in-addr.arpa", oct[3], oct[2], oct[1], oct[0]);
    let class = match oct[0] {
        0..=127 => "Class A",
        128..=191 => "Class B",
        192..=223 => "Class C",
        224..=239 => "Class D (Multicast)",
        _ => "Class E (Reserved)",
    };

    let structured = json!({
        "ipv4": ip.to_string(),
        "decimal": n,
        "hex": format!("0x{n:08x}"),
        "hex_dotted": hex_dotted,
        "binary": binary,
        "ipv6_mapped": ipv6_mapped,
        "ipv6_6to4": ipv6_6to4,
        "reverse_dns": rdns,
        "class": class,
        "is_private": ip.is_private(),
        "is_loopback": ip.is_loopback(),
        "is_link_local": ip.is_link_local(),
    });
    let text = serde_json::to_string_pretty(&structured)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, structured))
}

fn ip_range_to_cidr(raw: &str) -> ToolResult<ToolOutput> {
    let parts: Vec<&str> = raw
        .split(['-', ',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() != 2 {
        return Err(ToolError::InvalidInput(
            "expected two IPv4 addresses separated by `-`, `,`, or newline (e.g. `192.168.1.0 - 192.168.1.255`)".to_owned(),
        ));
    }
    let a: Ipv4Addr = parts[0]
        .parse()
        .map_err(|_| ToolError::InvalidInput(format!("invalid start IPv4 `{}`", parts[0])))?;
    let b: Ipv4Addr = parts[1]
        .parse()
        .map_err(|_| ToolError::InvalidInput(format!("invalid end IPv4 `{}`", parts[1])))?;
    let (mut start, end) = {
        let ua = u32::from(a);
        let ub = u32::from(b);
        if ua <= ub {
            (ua, ub)
        } else {
            (ub, ua)
        }
    };

    let mut cidrs = Vec::new();
    let total_hosts = u64::from(end) - u64::from(start) + 1;

    while start <= end {
        let max_align = if start == 0 {
            32
        } else {
            start.trailing_zeros()
        };
        let remaining = u64::from(end) - u64::from(start) + 1;
        let max_size_bits = 63 - remaining.leading_zeros();
        let host_bits = max_align.min(max_size_bits);
        let prefix = 32 - host_bits;
        cidrs.push(format!("{}/{prefix}", Ipv4Addr::from(start)));
        let block_size = 1u64 << host_bits;
        if u64::from(start) + block_size > u64::from(u32::MAX) {
            break;
        }
        start = (u64::from(start) + block_size) as u32;
    }

    let structured = json!({
        "start": Ipv4Addr::from(u32::from(a).min(u32::from(b))).to_string(),
        "end": Ipv4Addr::from(u32::from(a).max(u32::from(b))).to_string(),
        "total_addresses": total_hosts,
        "cidrs": cidrs,
    });
    let text = format!(
        "Range: {} - {} ({total_hosts} addresses)\n\nMinimal CIDR Blocks ({}):\n{}",
        structured["start"].as_str().unwrap_or(""),
        structured["end"].as_str().unwrap_or(""),
        cidrs.len(),
        cidrs.join("\n")
    );
    Ok(ToolOutput::with_structured(text, structured))
}

fn generate_ipv6_ula(seed_mac: &str) -> ToolResult<ToolOutput> {
    let mut global_id = [0u8; 5];
    if seed_mac.is_empty() {
        rand::rng().fill(&mut global_id);
    } else {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(
            chrono::Utc::now()
                .timestamp_nanos_opt()
                .unwrap_or(0)
                .to_be_bytes(),
        );
        h.update(seed_mac.as_bytes());
        let digest = h.finalize();
        global_id.copy_from_slice(&digest[..5]);
    }

    let mut octets = [0u8; 16];
    octets[0] = 0xfd;
    octets[1..6].copy_from_slice(&global_id);
    let prefix_48 = Ipv6Addr::from(octets);
    let mut end_octets = octets;
    for b in &mut end_octets[6..] {
        *b = 0xff;
    }
    let last_addr = Ipv6Addr::from(end_octets);
    let first_subnet = format!("{prefix_48}/64");

    let structured = json!({
        "rfc": "RFC 4193",
        "prefix_48": format!("{prefix_48}/48"),
        "first_subnet_64": first_subnet,
        "range_start": prefix_48.to_string(),
        "range_end": last_addr.to_string(),
        "global_id_hex": hex::encode(global_id),
    });
    let text = serde_json::to_string_pretty(&structured)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, structured))
}

fn mac_lookup(raw: &str) -> ToolResult<ToolOutput> {
    let hex_only: String = raw
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if hex_only.len() != 12 {
        return Err(ToolError::InvalidInput(
            "expected a 48-bit MAC address (12 hex digits, e.g. `DC:A6:32:12:34:56`)".to_owned(),
        ));
    }
    let b: Vec<&str> = (0..6).map(|i| &hex_only[i * 2..i * 2 + 2]).collect();
    let colon = b.join(":");
    let dash = b.join("-");
    let cisco = format!("{}{}.{}{}.{}{}", b[0], b[1], b[2], b[3], b[4], b[5]).to_ascii_lowercase();
    let oui = format!("{}:{}:{}", b[0], b[1], b[2]);
    let first_byte = u8::from_str_radix(b[0], 16).unwrap_or(0);
    let multicast = (first_byte & 0x01) != 0;
    let locally_admin = (first_byte & 0x02) != 0;

    let vendor = OUI_VENDORS
        .iter()
        .find(|&&(prefix, _)| prefix == oui)
        .map(|&(_, v)| v)
        .unwrap_or(if locally_admin {
            "Locally Administered / Randomized MAC"
        } else {
            "Unknown (not in built-in OUI table)"
        });

    // EUI-64 link-local IPv6
    let eui_b0 = first_byte ^ 0x02;
    let link_local = format!(
        "fe80::{:02x}{}:{}ff:fe{}:{}{}",
        eui_b0,
        b[1].to_ascii_lowercase(),
        b[2].to_ascii_lowercase(),
        b[3].to_ascii_lowercase(),
        b[4].to_ascii_lowercase(),
        b[5].to_ascii_lowercase()
    );

    let structured = json!({
        "colon": colon,
        "dash": dash,
        "cisco": cisco,
        "bare": hex_only,
        "oui": oui,
        "vendor": vendor,
        "unicast_or_multicast": if multicast { "Multicast" } else { "Unicast" },
        "administration": if locally_admin { "Locally Administered (LAA)" } else { "Universally Administered (UAA)" },
        "ipv6_link_local_eui64": link_local,
    });
    let text = serde_json::to_string_pretty(&structured)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, structured))
}

fn mime_lookup(query: &str) -> ToolResult<ToolOutput> {
    let q = query.trim().trim_start_matches('.').to_ascii_lowercase();
    let matches: Vec<serde_json::Value> = MIME_TABLE
        .iter()
        .filter(|&&(ext, mime, desc)| {
            q.is_empty()
                || ext.contains(&q)
                || mime.to_ascii_lowercase().contains(&q)
                || desc.to_ascii_lowercase().contains(&q)
        })
        .map(|&(ext, mime, desc)| json!({ "extension": format!(".{ext}"), "mime": mime, "description": desc }))
        .collect();

    if matches.is_empty() {
        return Err(ToolError::InvalidInput(format!(
            "no MIME entry matched `{query}`"
        )));
    }
    let lines: Vec<String> = matches
        .iter()
        .map(|m| {
            format!(
                "{:<8} {:<30} {}",
                m["extension"].as_str().unwrap_or(""),
                m["mime"].as_str().unwrap_or(""),
                m["description"].as_str().unwrap_or("")
            )
        })
        .collect();
    Ok(ToolOutput::with_structured(
        lines.join("\n"),
        json!({ "query": query, "count": matches.len(), "matches": matches }),
    ))
}

fn port_lookup(query: &str) -> ToolResult<ToolOutput> {
    let q = query.trim().to_ascii_lowercase();
    let matches: Vec<serde_json::Value> = PORT_TABLE
        .iter()
        .filter(|&&(port, proto, svc, desc)| {
            q.is_empty()
                || port.to_string() == q
                || port.to_string().contains(&q)
                || proto.to_ascii_lowercase().contains(&q)
                || svc.to_ascii_lowercase().contains(&q)
                || desc.to_ascii_lowercase().contains(&q)
        })
        .map(|&(port, proto, svc, desc)| {
            json!({ "port": port, "protocol": proto, "service": svc, "description": desc })
        })
        .collect();

    if matches.is_empty() {
        return Err(ToolError::InvalidInput(format!(
            "no common port matched `{query}`"
        )));
    }
    let lines: Vec<String> = matches
        .iter()
        .map(|m| {
            format!(
                "{:<6} {:<8} {:<15} {}",
                m["port"].as_u64().unwrap_or(0),
                m["protocol"].as_str().unwrap_or(""),
                m["service"].as_str().unwrap_or(""),
                m["description"].as_str().unwrap_or("")
            )
        })
        .collect();
    Ok(ToolOutput::with_structured(
        lines.join("\n"),
        json!({ "query": query, "count": matches.len(), "matches": matches }),
    ))
}
