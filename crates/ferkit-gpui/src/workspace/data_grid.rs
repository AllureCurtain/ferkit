//! The grid is read-only. Export uses the original output editor.
use super::FerKitWorkspace;
use ferkit_core::{CancellationToken, ToolOutput};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::*;
use std::sync::Arc;

pub(super) struct DataGrid {
    headers: csv::StringRecord,
    rows: Vec<csv::StringRecord>,
}
impl DataGrid {
    pub(super) fn parse(out: &ToolOutput, token: &CancellationToken) -> Option<Arc<Self>> {
        if out.structured.as_ref()?["format"] != "csv" || out.text.len() > 64 * 1024 * 1024 {
            return None;
        }
        let mut csv = csv::Reader::from_reader(out.text.as_bytes());
        let headers = csv.headers().ok()?.clone();
        if headers.is_empty() || headers.len() > 128 {
            return None;
        }
        let mut rows = Vec::new();
        for record in csv.records() {
            if token.is_cancelled() || rows.len() >= 250000 || rows.len() * headers.len() >= 4000000
            {
                return None;
            }
            rows.push(record.ok()?);
        }
        Some(Arc::new(Self { headers, rows }))
    }
}

fn line(index: usize, record: &csv::StringRecord, cx: &App) -> Div {
    let theme = cx.theme();
    let mut row = h_flex()
        .h(px(28.))
        .flex_shrink_0()
        .border_b_1()
        .border_color(theme.border)
        .text_sm()
        .child(
            div()
                .w(px(72.))
                .px_2()
                .text_color(theme.muted_foreground)
                .child(if index == 0 {
                    "#".to_owned()
                } else {
                    index.to_string()
                }),
        );
    for cell in record {
        let label = cell
            .chars()
            .take(160)
            .collect::<String>()
            .replace(['\n', '\r'], " ");
        row = row.child(
            div()
                .flex_shrink_0()
                .w(px(156.))
                .px_2()
                .border_l_1()
                .border_color(theme.border)
                .truncate()
                .child(label),
        );
    }
    row
}
impl FerKitWorkspace {
    pub(super) fn render_grid(&self, cx: &App) -> Option<AnyElement> {
        let data = self.data_grid.clone()?;
        let width = 72. + 156. * data.headers.len() as f32;
        let header = line(0, &data.headers, cx).bg(cx.theme().muted);
        let list = uniform_list("table-rows", data.rows.len(), move |range, _, cx| {
            range
                .map(|i| line(i + 1, &data.rows[i], cx))
                .collect::<Vec<_>>()
        })
        .flex_1()
        .min_h_0()
        .w_full();
        Some(
            div()
                .id("table-columns")
                .size_full()
                .overflow_x_scroll()
                .child(
                    v_flex()
                        .h_full()
                        .flex_shrink_0()
                        .w(px(width))
                        .child(header)
                        .child(list),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{CancellationToken, DataGrid, ToolOutput};
    #[test]
    fn grid_preserves_multiline_cells_at_one_hundred_thousand_rows() {
        let content = format!("key,text\n{}", "001,\"line\nbreak\"\n".repeat(100000));
        let out = ToolOutput::with_structured(content, serde_json::json!({"format":"csv"}));
        let token = CancellationToken::new();
        let grid = DataGrid::parse(&out, &token).unwrap();
        assert_eq!(grid.rows.len(), 100000);
        assert_eq!(&grid.rows[99999][1], "line\nbreak");
        token.cancel();
        assert!(DataGrid::parse(&out, &token).is_none());
    }
}
