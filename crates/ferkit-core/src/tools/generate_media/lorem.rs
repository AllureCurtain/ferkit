//! Developer Placeholder & Mock JSON Generator (`lorem-gen`).

use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

/// Generates placeholder paragraphs, sentences, words, or mock JSON user records.
pub struct LoremGenTool;

const LOREM_SENTENCES: &[&str] = &[
    "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.",
    "Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat.",
    "Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur.",
    "Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum.",
    "Sed ut perspiciatis unde omnis iste natus error sit voluptatem accusantium doloremque laudantium.",
    "Nemo enim ipsam voluptatem quia voluptas sit aspernatur aut odit aut fugit, sed quia consequuntur magni dolores eos.",
];

const MOCK_NAMES: &[(&str, &str, &str)] = &[
    ("Ada Lovelace", "ada@ferkit.dev", "staff-engineer"),
    ("Linus Torvalds", "linus@ferkit.dev", "kernel-architect"),
    ("Grace Hopper", "grace@ferkit.dev", "compiler-lead"),
    ("Ken Thompson", "ken@ferkit.dev", "systems-fellow"),
    (
        "Margaret Hamilton",
        "margaret@ferkit.dev",
        "flight-software-director",
    ),
    ("Graydon Hoare", "graydon@ferkit.dev", "language-designer"),
];

impl Tool for LoremGenTool {
    fn id(&self) -> &'static str {
        "lorem-gen"
    }

    fn name(&self) -> &'static str {
        "Lorem Ipsum & Mock JSON"
    }

    fn summary(&self) -> &'static str {
        "Generate placeholder paragraphs, sentences, words, or realistic mock JSON user records"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn is_deterministic(&self) -> bool {
        false
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["lorem", "mock-json", "placeholder"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "lorem",
            "ipsum",
            "mock",
            "fixture",
            "seed",
            "json",
            "placeholder",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Generator Mode",
                "Generate prose placeholder text or structured JSON API fixtures",
                vec!["paragraphs", "sentences", "words", "mock-users-json"],
                "paragraphs",
            ),
            OptionSpec::int_opt(
                "count",
                "Count",
                "Number of paragraphs, sentences, words, or JSON records",
                3,
                Some(1),
                Some(500),
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        if options.get_str("mode", "paragraphs") == "mock-users-json" {
            (None, Some("json"))
        } else {
            (None, None)
        }
    }

    fn execute(
        &self,
        _input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let mode = options.get_str("mode", "paragraphs");
        let count = options.get_i64("count", 3).clamp(1, 500) as usize;

        match mode {
            "paragraphs" => {
                let mut paras = Vec::with_capacity(count);
                for p in 0..count {
                    let s1 = LOREM_SENTENCES[(p * 3) % LOREM_SENTENCES.len()];
                    let s2 = LOREM_SENTENCES[(p * 3 + 1) % LOREM_SENTENCES.len()];
                    let s3 = LOREM_SENTENCES[(p * 3 + 2) % LOREM_SENTENCES.len()];
                    paras.push(format!("{s1} {s2} {s3}"));
                }
                let text = paras.join("\n\n");
                Ok(ToolOutput::with_structured(
                    text.clone(),
                    json!({ "mode": mode, "count": count, "text": text }),
                ))
            }
            "sentences" => {
                let out: Vec<&str> = (0..count)
                    .map(|i| LOREM_SENTENCES[i % LOREM_SENTENCES.len()])
                    .collect();
                let text = out.join(" ");
                Ok(ToolOutput::text(text))
            }
            "words" => {
                let pool: Vec<&str> = LOREM_SENTENCES
                    .iter()
                    .flat_map(|s| s.split_ascii_whitespace())
                    .map(|w| w.trim_matches([',', '.']))
                    .collect();
                let words: Vec<&str> = (0..count).map(|i| pool[i % pool.len()]).collect();
                Ok(ToolOutput::text(words.join(" ")))
            }
            "mock-users-json" => {
                let records: Vec<Value> = (0..count)
                    .map(|i| {
                        let (name, email_base, role) = MOCK_NAMES[i % MOCK_NAMES.len()];
                        let email = if i < MOCK_NAMES.len() {
                            email_base.to_owned()
                        } else {
                            let (local, dom) =
                                email_base.split_once('@').unwrap_or(("dev", "ferkit.dev"));
                            format!("{local}+{}@{dom}", i + 1)
                        };
                        json!({
                            "id": format!("usr_{:04}", i + 1),
                            "name": name,
                            "email": email,
                            "role": role,
                            "active": !i.is_multiple_of(5),
                            "plan": if i.is_multiple_of(2) { "pro" } else { "team" },
                        })
                    })
                    .collect();
                let val = Value::Array(records);
                let pretty = serde_json::to_string_pretty(&val)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(pretty, val))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported lorem generator mode `{other}`"),
            }),
        }
    }
}
