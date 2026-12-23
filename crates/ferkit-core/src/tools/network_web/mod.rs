//! Network, URL, HTTP & database-URI tools.

pub mod curl;
pub mod db_conn_str;
pub mod dns_records;
pub mod har_sanitize;
pub mod http_headers;
pub mod http_status;
pub mod ip_cidr;
pub mod ip_subnet_split;
pub mod net_lookup;
pub mod openapi_diff;
mod phone;
pub mod url_build;
pub mod url_defang;
pub mod url_parse;
pub mod user_agent;

pub use curl::CurlParseTool;
pub use db_conn_str::DbConnStrTool;
pub use dns_records::DnsRecordsTool;
pub use har_sanitize::HarSanitizeTool;
pub use http_headers::HttpHeadersTool;
pub use http_status::HttpStatusTool;
pub use ip_cidr::IpCidrTool;
pub use ip_subnet_split::IpSubnetSplitTool;
pub use net_lookup::NetLookupTool;
pub use openapi_diff::OpenApiDiffTool;
pub use url_build::UrlBuildTool;
pub use url_defang::UrlDefangTool;
pub use url_parse::UrlParseTool;
pub use user_agent::UserAgentTool;

use crate::registry::ToolRegistry;

/// Registers this category's tools into `registry`.
pub fn register(registry: &mut ToolRegistry) {
    registry.register(curl::CurlParseTool);
    registry.register(OpenApiDiffTool);
    registry.register(phone::PhoneFormat);
    registry.register(url_parse::UrlParseTool);
    registry.register(url_build::UrlBuildTool);
    registry.register(ip_cidr::IpCidrTool);
    registry.register(ip_subnet_split::IpSubnetSplitTool);
    registry.register(http_status::HttpStatusTool);
    registry.register(http_headers::HttpHeadersTool);
    registry.register(user_agent::UserAgentTool);
    registry.register(url_defang::UrlDefangTool);
    registry.register(net_lookup::NetLookupTool);
    registry.register(har_sanitize::HarSanitizeTool);
    registry.register(db_conn_str::DbConnStrTool);
    registry.register(dns_records::DnsRecordsTool);
}
