//! Time, timezone, cron, SLA & iCalendar tools.

pub mod duration_sla;
pub mod ical_tool;
pub mod time;
pub mod timezone_convert;

pub use duration_sla::DurationSlaTool;
pub use ical_tool::IcalTool;
pub use time::CronExplainTool;
pub use time::TimestampTool;
pub use timezone_convert::TimezoneConvertTool;

use crate::registry::ToolRegistry;

/// Registers this category's tools into `registry`.
pub fn register(registry: &mut ToolRegistry) {
    registry.register(time::TimestampTool);
    registry.register(timezone_convert::TimezoneConvertTool);
    registry.register(time::CronExplainTool);
    registry.register(duration_sla::DurationSlaTool);
    registry.register(ical_tool::IcalTool);
}
