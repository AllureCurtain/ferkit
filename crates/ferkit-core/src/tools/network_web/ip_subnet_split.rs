//! IPv4 / IPv6 CIDR Subnet Splitter, Containment & Overlap Checker (`ip-subnet-split`).

use std::net::IpAddr;

use ipnet::IpNet;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Splits an IPv4/IPv6 CIDR block into smaller subnets, checks whether IPs/CIDRs are contained
/// inside a parent network, or detects overlapping blocks across a multi-line CIDR list.
pub struct IpSubnetSplitTool;

impl Tool for IpSubnetSplitTool {
    fn id(&self) -> &'static str {
        "ip-subnet-split"
    }

    fn name(&self) -> &'static str {
        "CIDR Subnet Splitter & Overlap Checker"
    }

    fn summary(&self) -> &'static str {
        "Split IPv4/IPv6 CIDR blocks into subnets, check CIDR containment, or detect overlapping VPC ranges"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["subnet-split", "cidr-overlap", "cidr-contains"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "cidr",
            "subnet",
            "split",
            "overlap",
            "contains",
            "vpc",
            "ipv4",
            "ipv6",
            "network",
            "terraform",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Split a CIDR to a target prefix length, check overlaps across a list, or test containment",
                vec!["split", "check-overlaps", "contains"],
                "split",
            ),
            OptionSpec::int_opt(
                "new_prefix",
                "Target Prefix Length",
                "Desired subnet prefix length when splitting (e.g. 26 splits /24 into four /26 blocks)",
                26,
                Some(1),
                Some(128),
            ),
            OptionSpec::text_opt(
                "parent_cidr",
                "Parent CIDR",
                "Parent network block used in `contains` mode (e.g. 10.0.0.0/8)",
                "10.0.0.0/8",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("10.20.0.0/22"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mode = options.get_str("mode", "split");
        match mode {
            "split" => {
                let first = trimmed
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty() && !l.starts_with('#'))
                    .ok_or(ToolError::InvalidInput("input is empty".to_owned()))?;
                let net: IpNet = first
                    .parse()
                    .map_err(|e| ToolError::InvalidInput(format!("invalid CIDR `{first}`: {e}")))?;
                let new_prefix = options.get_i64("new_prefix", 26).clamp(1, 128) as u8;
                let max_p = net.max_prefix_len();
                if new_prefix <= net.prefix_len() || new_prefix > max_p {
                    return Err(ToolError::InvalidOption {
                        key: "new_prefix".to_owned(),
                        reason: format!(
                            "new_prefix ({new_prefix}) must be between {} and {max_p} for {net}",
                            net.prefix_len() + 1
                        ),
                    });
                }
                let diff = new_prefix - net.prefix_len();
                if diff > 12 {
                    return Err(ToolError::InvalidOption {
                        key: "new_prefix".to_owned(),
                        reason: format!(
                            "split would create {} subnets (limit 4096; reduce new_prefix)",
                            1u64 << diff.min(62)
                        ),
                    });
                }
                let subnets: Vec<IpNet> = net
                    .subnets(new_prefix)
                    .map_err(|e| ToolError::InvalidOption {
                        key: "mode".to_owned(),
                        reason: (e.to_string()),
                    })?
                    .collect();
                let mut lines = vec![format!(
                    "Split {net} into {} x /{new_prefix} subnets:",
                    subnets.len()
                )];
                let mut items = Vec::with_capacity(subnets.len());
                for (i, sub) in subnets.iter().enumerate() {
                    cancel.check()?;
                    lines.push(format!(
                        "{:>4}. {:<22} range: {} .. {}",
                        i + 1,
                        sub.to_string(),
                        sub.network(),
                        sub.broadcast()
                    ));
                    items.push(json!({
                        "cidr": sub.to_string(),
                        "network": sub.network().to_string(),
                        "broadcast": sub.broadcast().to_string(),
                    }));
                }
                Ok(ToolOutput::with_structured(
                    lines.join("\n"),
                    json!({"parent": net.to_string(), "new_prefix": new_prefix, "count": items.len(), "subnets": items}),
                ))
            }
            "check-overlaps" => {
                let mut nets: Vec<IpNet> = Vec::new();
                for line in trimmed.lines() {
                    let l = line.trim();
                    if l.is_empty() || l.starts_with('#') {
                        continue;
                    }
                    let net: IpNet = l
                        .parse()
                        .map_err(|e| ToolError::InvalidInput(format!("invalid CIDR `{l}`: {e}")))?;
                    nets.push(net);
                }
                if nets.len() < 2 {
                    return Err(ToolError::InvalidInput(
                        "provide at least 2 CIDR blocks (one per line) to check overlaps".into(),
                    ));
                }
                let mut overlaps = Vec::new();
                for i in 0..nets.len() {
                    for j in (i + 1)..nets.len() {
                        cancel.check()?;
                        let a = nets[i];
                        let b = nets[j];
                        if a.contains(&b) || b.contains(&a) {
                            let relation = if a == b {
                                "identical"
                            } else if a.contains(&b) {
                                "contains"
                            } else {
                                "contained_by"
                            };
                            overlaps.push(json!({
                                "a": a.to_string(),
                                "b": b.to_string(),
                                "relation": relation,
                            }));
                        }
                    }
                }
                let summary_text = if overlaps.is_empty() {
                    format!(
                        "CLEAN: 0 overlaps detected across {} CIDR blocks.",
                        nets.len()
                    )
                } else {
                    let mut lines = vec![format!(
                        "CONFLICT: {} overlap(s) detected across {} CIDR blocks:",
                        overlaps.len(),
                        nets.len()
                    )];
                    for ov in &overlaps {
                        lines.push(format!(
                            "  - {}  [{}]  {}",
                            ov["a"].as_str().unwrap_or(""),
                            ov["relation"].as_str().unwrap_or(""),
                            ov["b"].as_str().unwrap_or(""),
                        ));
                    }
                    lines.join("\n")
                };
                Ok(ToolOutput::with_structured(
                    summary_text,
                    json!({"checked": nets.len(), "has_overlaps": !overlaps.is_empty(), "overlaps": overlaps}),
                ))
            }
            "contains" => {
                let parent_str = options.get_str("parent_cidr", "10.0.0.0/8").trim();
                let parent: IpNet = parent_str.parse().map_err(|e| ToolError::InvalidOption {
                    key: "parent_cidr".to_owned(),
                    reason: format!("invalid parent_cidr `{parent_str}`: {e}"),
                })?;
                let mut results = Vec::new();
                let mut lines = vec![format!("Testing containment inside {parent}:")];
                for line in trimmed.lines() {
                    let l = line.trim();
                    if l.is_empty() || l.starts_with('#') {
                        continue;
                    }
                    let matched = if let Ok(sub) = l.parse::<IpNet>() {
                        parent.contains(&sub)
                    } else if let Ok(ip) = l.parse::<IpAddr>() {
                        parent.contains(&ip)
                    } else {
                        return Err(ToolError::InvalidInput(format!("invalid IP or CIDR `{l}`")));
                    };
                    lines.push(format!("  [{}] {}", if matched { "IN " } else { "OUT" }, l));
                    results.push(json!({"target": l, "contained": matched}));
                }
                Ok(ToolOutput::with_structured(
                    lines.join("\n"),
                    json!({"parent": parent.to_string(), "results": results}),
                ))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}
