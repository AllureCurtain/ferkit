//! IPv4 / IPv6 CIDR Subnet Calculator (`ip-cidr`).

use std::net::{IpAddr, Ipv4Addr};
use std::str::FromStr;

use ipnet::{IpNet, Ipv4Net, Ipv6Net};
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::ToolOptions;
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Calculates IPv4 / IPv6 CIDR subnet ranges, masks, broadcast, and usable host counts.
pub struct IpCidrTool;

impl Tool for IpCidrTool {
    fn id(&self) -> &'static str {
        "ip-cidr"
    }

    fn name(&self) -> &'static str {
        "IP / CIDR Subnet Calculator"
    }

    fn summary(&self) -> &'static str {
        "Calculate IPv4 & IPv6 CIDR network address, subnet mask, wildcard, broadcast, and host range"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["cidr", "subnet"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["ip", "ipv4", "ipv6", "cidr", "subnet", "netmask", "network"]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if !s.contains(char::is_whitespace) && s.contains('/') && IpNet::from_str(s).is_ok() {
            Confidence::new(0.91)
        } else {
            Confidence::NONE
        }
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("192.168.10.42/24"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        _options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let s = raw.trim();
        if s.is_empty() {
            return Err(ToolError::InvalidInput(
                "expected IPv4/IPv6 address or CIDR (e.g. `192.168.1.10/24` or `10.0.0.0/16`)"
                    .to_owned(),
            ));
        }

        let net = if s.contains('/') {
            IpNet::from_str(s)
                .map_err(|e| ToolError::InvalidInput(format!("invalid CIDR `{s}`: {e}")))?
        } else {
            let addr = IpAddr::from_str(s)
                .map_err(|e| ToolError::InvalidInput(format!("invalid IP `{s}`: {e}")))?;
            match addr {
                IpAddr::V4(v4) => IpNet::V4(Ipv4Net::from(v4)),
                IpAddr::V6(v6) => IpNet::V6(Ipv6Net::from(v6)),
            }
        };

        let structured = match net {
            IpNet::V4(v4) => {
                let prefix = v4.prefix_len();
                let total_addresses: u64 = 1u64 << (32 - prefix as u32);
                let usable_hosts: u64 = match prefix {
                    32 => 1,
                    31 => 2,
                    _ => total_addresses.saturating_sub(2),
                };
                let net_u32 = u32::from(v4.network());
                let bcast_u32 = u32::from(v4.broadcast());
                let (first_host, last_host) = if prefix >= 31 {
                    (v4.network(), v4.broadcast())
                } else {
                    (
                        Ipv4Addr::from(net_u32.saturating_add(1)),
                        Ipv4Addr::from(bcast_u32.saturating_sub(1)),
                    )
                };
                json!({
                    "version": "IPv4",
                    "input": s,
                    "cidr": format!("{}/{}", v4.network(), prefix),
                    "network_address": v4.network().to_string(),
                    "broadcast_address": v4.broadcast().to_string(),
                    "netmask": v4.netmask().to_string(),
                    "hostmask_wildcard": v4.hostmask().to_string(),
                    "prefix_len": prefix,
                    "first_usable_host": first_host.to_string(),
                    "last_usable_host": last_host.to_string(),
                    "total_addresses": total_addresses,
                    "usable_hosts": usable_hosts,
                    "is_private": v4.addr().is_private(),
                    "is_loopback": v4.addr().is_loopback(),
                })
            }
            IpNet::V6(v6) => {
                let prefix = v6.prefix_len();
                let host_bits = 128 - prefix as u32;
                let total_str = if host_bits < 64 {
                    (1u128 << host_bits).to_string()
                } else {
                    format!("2^{host_bits}")
                };
                json!({
                    "version": "IPv6",
                    "input": s,
                    "cidr": format!("{}/{}", v6.network(), prefix),
                    "network_address": v6.network().to_string(),
                    "last_address": v6.broadcast().to_string(),
                    "netmask": v6.netmask().to_string(),
                    "prefix_len": prefix,
                    "total_addresses": total_str,
                    "is_loopback": v6.addr().is_loopback(),
                    "is_unique_local": (v6.addr().segments()[0] & 0xfe00) == 0xfc00,
                })
            }
        };

        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}
