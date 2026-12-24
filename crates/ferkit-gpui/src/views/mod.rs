//! Dynamic view components and layout archetypes for `ferkit-gpui`.

pub mod command_palette;
pub mod editor_pane;
pub mod pipeline_canvas;
pub mod preview;
pub mod settings_modal;
pub mod sidebar;
pub mod status_bar;
pub mod tab_strip;
pub mod toolbar;

use std::sync::OnceLock;

use ferkit_core::ToolRegistry;

use crate::theme::PIPELINE_TARGET_ID;

/// Selects which editor layout archetype a tab/tool should mount inside the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolViewLayout {
    /// Standard left-input / right-output large-text editor (`EditorState` + `EditorState`).
    DualPaneTransform,
    /// Two editable input panes (`Left` & `Right`) paired with a virtualized native `Diff` view.
    SideBySideDiff,
    /// Two editable input panes on top paired with a syntax-highlighted readonly output editor below.
    TwoPaneCompare,
    /// Multi-step CyberChef-style visual recipe composer with per-step traces and CLI export.
    PipelineCanvas,
}

impl ToolViewLayout {
    pub fn for_tool(target_id: &str, is_two_pane: bool) -> Self {
        if target_id == PIPELINE_TARGET_ID {
            return Self::PipelineCanvas;
        }
        static NATIVE_DIFF_TOOLS: OnceLock<Vec<&'static str>> = OnceLock::new();
        let native_diff_tools = NATIVE_DIFF_TOOLS.get_or_init(|| {
            ToolRegistry::with_builtin_tools()
                .list()
                .iter()
                .filter(|tool| tool.supports_native_diff())
                .map(|tool| tool.id())
                .collect()
        });
        if native_diff_tools.contains(&target_id) {
            Self::SideBySideDiff
        } else if is_two_pane {
            Self::TwoPaneCompare
        } else {
            Self::DualPaneTransform
        }
    }

    pub fn is_two_pane(self) -> bool {
        matches!(self, Self::SideBySideDiff | Self::TwoPaneCompare)
    }
}
