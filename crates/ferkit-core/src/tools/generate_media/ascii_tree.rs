//! Directory Tree (`├──` / `└──`) & Unicode/ASCII Box Table Generator (`ascii-tree`).

use std::collections::BTreeMap;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Turns flat file paths or indented outlines into crisp Unicode (`├──` / `└──`) or ASCII
/// directory trees, or renders CSV/TSV/pipe tables into box-drawn terminal/README tables.
pub struct AsciiTreeTool;

impl Tool for AsciiTreeTool {
    fn id(&self) -> &'static str {
        "ascii-tree"
    }

    fn name(&self) -> &'static str {
        "Directory Tree & ASCII Table"
    }

    fn summary(&self) -> &'static str {
        "Generate Unicode/ASCII directory trees from file paths or outlines, or draw box tables"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["dir-tree", "tree-gen", "box-table"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "tree",
            "directory",
            "ascii",
            "unicode",
            "box",
            "table",
            "readme",
            "diagram",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Build a tree from slash-separated paths, an indented outline, or draw a box table",
                vec!["paths-to-tree", "indent-to-tree", "ascii-table"],
                "paths-to-tree",
            ),
            OptionSpec::select_opt(
                "style",
                "Drawing Style",
                "Use Unicode box-drawing characters or 7-bit pure ASCII",
                vec!["unicode", "ascii"],
                "unicode",
            ),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("crates/ferkit-core/src/lib.rs\ncrates/ferkit-core/src/tools/mod.rs\ncrates/ferkit-cli/src/main.rs\ncrates/ferkit-gpui/src/workspace/mod.rs\nCargo.toml\nREADME.md"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        if raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mode = options.get_str("mode", "paths-to-tree");
        let unicode = options.get_str("style", "unicode") != "ascii";

        let out = match mode {
            "paths-to-tree" => render_paths_tree(&raw, unicode),
            "indent-to-tree" => render_indent_tree(&raw, unicode),
            "ascii-table" => render_box_table(&raw, unicode)?,
            other => {
                return Err(ToolError::InvalidOption {
                    key: "mode".to_owned(),
                    reason: format!("unsupported mode `{other}`"),
                })
            }
        };
        Ok(ToolOutput::text(out))
    }
}

#[derive(Default)]
struct TreeNode {
    children: BTreeMap<String, TreeNode>,
}

impl TreeNode {
    fn insert_path(&mut self, parts: &[&str]) {
        if let Some((first, rest)) = parts.split_first() {
            if first.is_empty() {
                self.insert_path(rest);
                return;
            }
            self.children
                .entry((*first).to_owned())
                .or_default()
                .insert_path(rest);
        }
    }

    fn render(&self, prefix: &str, unicode: bool, out: &mut Vec<String>) {
        let count = self.children.len();
        for (i, (name, child)) in self.children.iter().enumerate() {
            let is_last = i + 1 == count;
            let branch = match (unicode, is_last) {
                (true, false) => "├── ",
                (true, true) => "└── ",
                (false, false) => "|-- ",
                (false, true) => "\\-- ",
            };
            let suffix = if child.children.is_empty() { "" } else { "/" };
            out.push(format!("{prefix}{branch}{name}{suffix}"));
            let next_prefix = match (unicode, is_last) {
                (true, false) => format!("{prefix}│   "),
                (true, true) => format!("{prefix}    "),
                (false, false) => format!("{prefix}|   "),
                (false, true) => format!("{prefix}    "),
            };
            child.render(&next_prefix, unicode, out);
        }
    }
}

fn render_paths_tree(raw: &str, unicode: bool) -> String {
    let mut root = TreeNode::default();
    for line in raw.lines() {
        let trimmed = line.trim().trim_start_matches("./");
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = trimmed
            .split(['/', '\\'])
            .filter(|p| !p.is_empty())
            .collect();
        root.insert_path(&parts);
    }
    let mut out = vec![".".to_owned()];
    root.render("", unicode, &mut out);
    out.join("\n")
}

struct OutlineNode {
    label: String,
    children: Vec<OutlineNode>,
}

fn render_indent_tree(raw: &str, unicode: bool) -> String {
    let mut items: Vec<(usize, String)> = Vec::new();
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let expanded = line.replace('\t', "  ");
        let indent = expanded.chars().take_while(|c| *c == ' ').count();
        let label = expanded
            .trim()
            .trim_start_matches("- ")
            .trim_start_matches("* ")
            .to_owned();
        items.push((indent, label));
    }

    let roots = build_outline(&items);
    let mut out = Vec::new();
    render_outline_nodes(&roots, "", unicode, &mut out);
    out.join("\n")
}

fn build_outline(items: &[(usize, String)]) -> Vec<OutlineNode> {
    let mut roots: Vec<OutlineNode> = Vec::new();
    let mut stack: Vec<(usize, OutlineNode)> = Vec::new();

    for (indent, label) in items {
        let node = OutlineNode {
            label: label.clone(),
            children: Vec::new(),
        };
        while let Some((top_indent, _)) = stack.last() {
            if *top_indent >= *indent {
                let (_, finished) = stack
                    .pop()
                    .expect("stack is non-empty because stack.last() just returned Some");
                if let Some((_, parent)) = stack.last_mut() {
                    parent.children.push(finished);
                } else {
                    roots.push(finished);
                }
            } else {
                break;
            }
        }
        stack.push((*indent, node));
    }
    while let Some((_, finished)) = stack.pop() {
        if let Some((_, parent)) = stack.last_mut() {
            parent.children.push(finished);
        } else {
            roots.push(finished);
        }
    }
    roots
}

fn render_outline_nodes(nodes: &[OutlineNode], prefix: &str, unicode: bool, out: &mut Vec<String>) {
    let n = nodes.len();
    for (i, node) in nodes.iter().enumerate() {
        let is_last = i + 1 == n;
        let branch = match (unicode, is_last) {
            (true, false) => "├── ",
            (true, true) => "└── ",
            (false, false) => "|-- ",
            (false, true) => "\\-- ",
        };
        out.push(format!("{prefix}{branch}{}", node.label));
        let next = match (unicode, is_last) {
            (true, false) => format!("{prefix}│   "),
            (true, true) => format!("{prefix}    "),
            (false, false) => format!("{prefix}|   "),
            (false, true) => format!("{prefix}    "),
        };
        render_outline_nodes(&node.children, &next, unicode, out);
    }
}

fn render_box_table(raw: &str, unicode: bool) -> ToolResult<String> {
    let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return Err(ToolError::InvalidInput("input is empty".to_owned()));
    }
    let delim = if lines[0].contains('\t') {
        '\t'
    } else if lines[0].contains('|') {
        '|'
    } else {
        ','
    };

    let mut rows: Vec<Vec<String>> = Vec::new();
    for line in lines {
        let t = line.trim().trim_matches('|');
        let cells: Vec<String> = t.split(delim).map(|c| c.trim().to_owned()).collect();
        // Skip markdown divider rows like `--- | ---`
        if cells
            .iter()
            .all(|c| c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' '))
        {
            continue;
        }
        rows.push(cells);
    }
    if rows.is_empty() {
        return Err(ToolError::InvalidInput("no table rows found".into()));
    }

    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![0usize; cols];
    for r in &rows {
        for (i, cell) in r.iter().enumerate() {
            widths[i] = widths[i].max(display_width(cell));
        }
    }

    let (tl, tm, tr, ml, mm, mr, bl, bm, br, h, v) = if unicode {
        ("┌", "┬", "┐", "├", "┼", "┤", "└", "┴", "┘", "─", "│")
    } else {
        ("+", "+", "+", "+", "+", "+", "+", "+", "+", "-", "|")
    };

    let border = |l: &str, m: &str, r: &str| -> String {
        let segs: Vec<String> = widths.iter().map(|&w| h.repeat(w + 2)).collect();
        format!("{l}{}{r}", segs.join(m))
    };

    let mut out = vec![border(tl, tm, tr)];
    for (ri, row) in rows.iter().enumerate() {
        let mut line = String::from(v);
        for (ci, &w) in widths.iter().enumerate() {
            let cell = row.get(ci).map(String::as_str).unwrap_or("");
            let pad = w.saturating_sub(display_width(cell));
            line.push(' ');
            line.push_str(cell);
            for _ in 0..pad {
                line.push(' ');
            }
            line.push(' ');
            line.push_str(v);
        }
        out.push(line);
        if ri == 0 && rows.len() > 1 {
            out.push(border(ml, mm, mr));
        }
    }
    out.push(border(bl, bm, br));
    Ok(out.join("\n"))
}

/// Approximate terminal column width (counts wide CJK chars as 2 columns).
fn display_width(s: &str) -> usize {
    s.chars()
        .map(|c| {
            let cp = c as u32;
            if (0x2e80..=0x9fff).contains(&cp)
                || (0xac00..=0xd7af).contains(&cp)
                || (0xf900..=0xfaff).contains(&cp)
                || (0xff01..=0xff60).contains(&cp)
            {
                2
            } else {
                1
            }
        })
        .sum()
}
