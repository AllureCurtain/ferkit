use super::FerKitWorkspace;
use ferkit_core::tools::json_data::json_tree::{tree_rows, TreeRow};
use ferkit_core::{CancellationToken, ToolOptions};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, Sizable as _};
use gpui_kit::*;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct JsonTree {
    document: Arc<serde_json::Value>,
    rows: Arc<Vec<TreeRow>>,
    visible: Vec<usize>,
    collapsed: HashSet<usize>,
}
impl JsonTree {
    pub fn parse(text: &str, options: &ToolOptions, cancel: &CancellationToken) -> Option<Self> {
        let document = serde_json::from_str(text).ok()?;
        let rows = tree_rows(&document, cancel).ok()?;
        let depth = options.get_i64("expand_depth", 2) as usize;
        let collapsed = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| (r.children > 0 && r.depth >= depth).then_some(i))
            .collect();
        let mut tree = Self {
            document: Arc::new(document),
            rows: Arc::new(rows),
            visible: Vec::new(),
            collapsed,
        };
        tree.refresh();
        Some(tree)
    }
    fn refresh(&mut self) {
        self.visible.clear();
        let mut skip = None;
        for (i, row) in self.rows.iter().enumerate() {
            if skip.is_some_and(|depth| row.depth > depth) {
                continue;
            }
            self.visible.push(i);
            skip = self.collapsed.contains(&i).then_some(row.depth);
        }
    }
}
impl FerKitWorkspace {
    pub(super) fn render_json_tree(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let data = self.json_tree.clone()?;
        let ws = cx.weak_entity();
        let locale = self.locale;
        let list = uniform_list("json-nodes", data.visible.len(), move |range, _, _| {
            range
                .map(|i| {
                    let index = data.visible[i];
                    let row = &data.rows[index];
                    let marker = if row.children == 0 {
                        "·"
                    } else if data.collapsed.contains(&index) {
                        "▸"
                    } else {
                        "▾"
                    };
                    let toggle = ws.clone();
                    let mut line = h_flex()
                        .h(px(28.))
                        .w_full()
                        .gap_1()
                        .pl(px((row.depth.min(24) * 12) as f32))
                        .child(
                            div()
                                .id(("json-node", index))
                                .flex_1()
                                .truncate()
                                .cursor_pointer()
                                .child(format!("{marker} {}", row.label))
                                .on_click(move |_, _, cx| {
                                    let _ = toggle.update(cx, |ws, cx| {
                                        if let Some(tree) = ws.json_tree.as_mut() {
                                            let tree = Arc::make_mut(tree);
                                            if !tree.collapsed.remove(&index) {
                                                tree.collapsed.insert(index);
                                            }
                                            tree.refresh();
                                            cx.notify();
                                        }
                                    });
                                }),
                        );
                    for (action, label) in [
                        ("select", locale.ui("tree_select")),
                        ("pointer", "Pointer"),
                        ("path", "JSONPath"),
                        ("value", locale.ui("tree_copy")),
                    ] {
                        let ws = ws.clone();
                        line = line.child(
                            Button::new((action, index))
                                .xsmall()
                                .ghost()
                                .label(label)
                                .on_click(move |_, window, cx| {
                                    let _ = ws.update(cx, |ws, cx| {
                                        let Some(tree) = &ws.json_tree else { return };
                                        let Some(row) = tree.rows.get(index) else {
                                            return;
                                        };
                                        if action == "select" {
                                            ws.set_text_option(
                                                "pointer",
                                                row.pointer.clone(),
                                                window,
                                                cx,
                                            );
                                            ws.rebuild_option_inputs(window, cx);
                                        } else if ws.options.enable_clipboard {
                                            let s = match action {
                                                "pointer" => row.pointer.clone(),
                                                "path" => row.path.clone(),
                                                _ => tree
                                                    .document
                                                    .pointer(&row.pointer)
                                                    .map(ToString::to_string)
                                                    .unwrap_or_default(),
                                            };
                                            cx.write_to_clipboard(ClipboardItem::new_string(s));
                                        }
                                    });
                                }),
                        );
                    }
                    line
                })
                .collect::<Vec<_>>()
        });
        Some(list.size_full().into_any_element())
    }
    pub(crate) fn apply_json_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active_tool = self.registry.get(self.active_tool_id);
        if !active_tool.as_ref().is_some_and(|t| t.supports_json_tree())
            || self.is_running
            || self.last_error.is_some()
        {
            return;
        }
        let text = self.output_editor.read(cx).text().to_string();
        if text.is_empty() {
            return;
        }
        self.set_select_option("action", "children".into(), window, cx);
        self.set_text_option("pointer", String::new(), window, cx);
        self.rebuild_option_inputs(window, cx);
        self.primary_input.update(cx, |state, cx| {
            state.replace_all(text, window, cx);
            state.focus(window, cx);
        });
    }
}
