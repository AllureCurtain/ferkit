//! Developer workflow, git, benchmark, package diff, and unit-formatting tools.

mod developer_tool;
mod git;
mod measurements;
mod packages;

use crate::ToolRegistry;

pub(super) fn register(registry: &mut ToolRegistry) {
    developer_tool::register(registry);
}
