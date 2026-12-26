//! Declarative option schema shared by CLI flags, Agent JSON Schema, and GPUI toolbars.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{ToolError, ToolResult};

/// Runtime value of a tool option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OptionValue {
    /// Boolean toggle value.
    Bool(bool),
    /// Signed 64-bit integer value.
    Int(i64),
    /// UTF-8 string value.
    Text(String),
}

impl OptionValue {
    /// Returns the inner boolean if this value is [`OptionValue::Bool`].
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner integer if this value is [`OptionValue::Int`].
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the inner string slice if this value is [`OptionValue::Text`].
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(v) => Some(v.as_str()),
            _ => None,
        }
    }
}

/// Supported UI / CLI control types for a tool parameter.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OptionKind {
    /// Boolean checkbox or flag.
    Bool,
    /// Integer input with optional inclusive bounds.
    Int {
        /// Optional inclusive minimum value.
        min: Option<i64>,
        /// Optional inclusive maximum value.
        max: Option<i64>,
    },
    /// Fixed list of allowed string values.
    Select {
        /// Allowed option values in display order.
        choices: Vec<&'static str>,
    },
    /// Free-form text input.
    Text,
}

/// Width hint for GUI text/select controls in declarative toolbars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionWidthHint {
    /// Narrow control for short flags or delimiters.
    Compact,
    /// Standard toolbar control width.
    #[default]
    Normal,
    /// Expanded control for long expressions or keys.
    Wide,
}

/// Declarative specification of a single tool option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OptionSpec {
    /// Unique machine-readable option key.
    pub key: &'static str,
    /// Human-readable label shown in UI controls.
    pub label: &'static str,
    /// Short help text describing what the option controls.
    pub description: &'static str,
    /// Control type and validation constraints.
    pub kind: OptionKind,
    /// Default value used when the option is omitted.
    pub default: OptionValue,
    /// Hint for GUI controls to mask sensitive values (API secrets, keys, passphrases).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
    /// Hint for GUI controls to give extra width/height for PEM blocks or long expressions.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub wide: bool,
    /// Explicit toolbar width hint (`Compact`, `Normal`, `Wide`).
    #[serde(skip_serializing_if = "is_normal_width")]
    pub width_hint: OptionWidthHint,
}

fn is_normal_width(hint: &OptionWidthHint) -> bool {
    *hint == OptionWidthHint::Normal
}

impl OptionSpec {
    /// Creates a boolean option specification.
    #[must_use]
    pub fn bool_opt(
        key: &'static str,
        label: &'static str,
        description: &'static str,
        default: bool,
    ) -> Self {
        Self {
            key,
            label,
            description,
            kind: OptionKind::Bool,
            default: OptionValue::Bool(default),
            secret: false,
            wide: false,
            width_hint: OptionWidthHint::Normal,
        }
    }

    /// Creates a bounded integer option specification.
    #[must_use]
    pub fn int_opt(
        key: &'static str,
        label: &'static str,
        description: &'static str,
        default: i64,
        min: Option<i64>,
        max: Option<i64>,
    ) -> Self {
        Self {
            key,
            label,
            description,
            kind: OptionKind::Int { min, max },
            default: OptionValue::Int(default),
            secret: false,
            wide: false,
            width_hint: OptionWidthHint::Normal,
        }
    }

    /// Creates a fixed-choice selection option specification.
    #[must_use]
    pub fn select_opt(
        key: &'static str,
        label: &'static str,
        description: &'static str,
        choices: Vec<&'static str>,
        default: &'static str,
    ) -> Self {
        Self {
            key,
            label,
            description,
            kind: OptionKind::Select { choices },
            default: OptionValue::Text(default.to_owned()),
            secret: false,
            wide: false,
            width_hint: OptionWidthHint::Normal,
        }
    }

    /// Creates a free-form text option specification.
    #[must_use]
    pub fn text_opt(
        key: &'static str,
        label: &'static str,
        description: &'static str,
        default: &'static str,
    ) -> Self {
        Self {
            key,
            label,
            description,
            kind: OptionKind::Text,
            default: OptionValue::Text(default.to_owned()),
            secret: false,
            wide: false,
            width_hint: OptionWidthHint::Normal,
        }
    }

    /// Marks this text option as sensitive (keys, passphrases, HMAC secrets).
    #[must_use]
    pub fn as_secret(mut self) -> Self {
        self.secret = true;
        self
    }

    /// Marks this text option as needing wider editor space (PEM keys, filters, regexes).
    #[must_use]
    pub fn as_wide(mut self) -> Self {
        self.wide = true;
        self.width_hint = OptionWidthHint::Wide;
        self
    }

    /// Marks this text option as needing compact toolbar width (delimiters, short flags).
    #[must_use]
    pub fn as_compact(mut self) -> Self {
        self.wide = false;
        self.width_hint = OptionWidthHint::Compact;
        self
    }

    /// Sets an explicit [`OptionWidthHint`].
    #[must_use]
    pub fn with_width_hint(mut self, hint: OptionWidthHint) -> Self {
        self.width_hint = hint;
        self.wide = hint == OptionWidthHint::Wide;
        self
    }

    /// Parses a raw CLI `key=value` string according to this option's `OptionKind`.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidOption`] if `raw` cannot be parsed as the expected type, is
    /// outside integer bounds, or is not in the allowed choice list.
    pub fn parse_raw(&self, raw: &str) -> ToolResult<OptionValue> {
        match &self.kind {
            OptionKind::Bool => match raw.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" | "on" => Ok(OptionValue::Bool(true)),
                "false" | "0" | "no" | "off" => Ok(OptionValue::Bool(false)),
                _ => Err(ToolError::InvalidOption {
                    key: self.key.to_owned(),
                    reason: format!("expected boolean (`true` or `false`), got `{raw}`"),
                }),
            },
            OptionKind::Int { min, max } => {
                let parsed: i64 = raw.trim().parse().map_err(|_| ToolError::InvalidOption {
                    key: self.key.to_owned(),
                    reason: format!("expected integer, got `{raw}`"),
                })?;
                validate_int_bounds(self.key, parsed, *min, *max)?;
                Ok(OptionValue::Int(parsed))
            }
            OptionKind::Select { choices } => {
                let candidate = raw.trim();
                if choices.contains(&candidate) {
                    Ok(OptionValue::Text(candidate.to_owned()))
                } else {
                    Err(ToolError::InvalidOption {
                        key: self.key.to_owned(),
                        reason: format!(
                            "invalid choice `{candidate}` (valid: {})",
                            choices.join(", ")
                        ),
                    })
                }
            }
            OptionKind::Text => Ok(OptionValue::Text(raw.to_owned())),
        }
    }

    /// Strictly parses a typed JSON value (used by MCP / Agent callers).
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidOption`] if `val` has the wrong JSON type, violates integer
    /// bounds, or is not in the allowed choice list.
    pub fn parse_json(&self, val: &Value) -> ToolResult<OptionValue> {
        match &self.kind {
            OptionKind::Bool => {
                val.as_bool()
                    .map(OptionValue::Bool)
                    .ok_or_else(|| ToolError::InvalidOption {
                        key: self.key.to_owned(),
                        reason: format!("expected JSON boolean, got {val}"),
                    })
            }
            OptionKind::Int { min, max } => {
                let parsed = val.as_i64().ok_or_else(|| ToolError::InvalidOption {
                    key: self.key.to_owned(),
                    reason: format!("expected JSON integer, got {val}"),
                })?;
                validate_int_bounds(self.key, parsed, *min, *max)?;
                Ok(OptionValue::Int(parsed))
            }
            OptionKind::Select { choices } => {
                let candidate = val.as_str().ok_or_else(|| ToolError::InvalidOption {
                    key: self.key.to_owned(),
                    reason: format!("expected JSON string, got {val}"),
                })?;
                if choices.contains(&candidate) {
                    Ok(OptionValue::Text(candidate.to_owned()))
                } else {
                    Err(ToolError::InvalidOption {
                        key: self.key.to_owned(),
                        reason: format!(
                            "invalid choice `{candidate}` (valid: {})",
                            choices.join(", ")
                        ),
                    })
                }
            }
            OptionKind::Text => val
                .as_str()
                .map(|s| OptionValue::Text(s.to_owned()))
                .ok_or_else(|| ToolError::InvalidOption {
                    key: self.key.to_owned(),
                    reason: format!("expected JSON string, got {val}"),
                }),
        }
    }

    /// Converts this option specification to a standard JSON Schema property descriptor.
    #[must_use]
    pub fn to_json_schema(&self) -> Value {
        match &self.kind {
            OptionKind::Bool => json!({
                "type": "boolean",
                "title": self.label,
                "description": self.description,
                "default": self.default,
            }),
            OptionKind::Int { min, max } => {
                let mut obj = serde_json::Map::new();
                obj.insert("type".into(), json!("integer"));
                obj.insert("title".into(), json!(self.label));
                obj.insert("description".into(), json!(self.description));
                obj.insert("default".into(), json!(self.default));
                if let Some(lo) = min {
                    obj.insert("minimum".into(), json!(lo));
                }
                if let Some(hi) = max {
                    obj.insert("maximum".into(), json!(hi));
                }
                Value::Object(obj)
            }
            OptionKind::Select { choices } => json!({
                "type": "string",
                "title": self.label,
                "description": self.description,
                "enum": choices,
                "default": self.default,
            }),
            OptionKind::Text => json!({
                "type": "string",
                "title": self.label,
                "description": self.description,
                "default": self.default,
            }),
        }
    }
}

fn validate_int_bounds(
    key: &str,
    parsed: i64,
    min: Option<i64>,
    max: Option<i64>,
) -> ToolResult<()> {
    if let Some(lo) = min {
        if parsed < lo {
            return Err(ToolError::InvalidOption {
                key: key.to_owned(),
                reason: format!("value {parsed} is less than minimum {lo}"),
            });
        }
    }
    if let Some(hi) = max {
        if parsed > hi {
            return Err(ToolError::InvalidOption {
                key: key.to_owned(),
                reason: format!("value {parsed} exceeds maximum {hi}"),
            });
        }
    }
    Ok(())
}

/// Validated key-value options map passed to `Tool::execute`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolOptions {
    values: BTreeMap<String, OptionValue>,
}

impl ToolOptions {
    /// Creates an empty options map.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Initializes options with the schema's defaults.
    #[must_use]
    pub fn from_defaults(schema: &[OptionSpec]) -> Self {
        let mut opts = Self::new();
        for spec in schema {
            opts.values
                .insert(spec.key.to_owned(), spec.default.clone());
        }
        opts
    }

    /// Builds validated `ToolOptions` from `key=value` pairs against a tool's schema.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidOption`] if any key is unknown or its value fails parsing.
    pub fn from_pairs<'a>(
        schema: &[OptionSpec],
        pairs: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> ToolResult<Self> {
        let mut opts = Self::from_defaults(schema);
        for (k, v) in pairs {
            let spec = schema
                .iter()
                .find(|s| s.key == k)
                .ok_or_else(|| unknown_option_error(k, schema))?;
            let parsed = spec.parse_raw(v)?;
            opts.values.insert(k.to_owned(), parsed);
        }
        Ok(opts)
    }

    /// Strictly parses options from a JSON object (rejecting unknown keys and type mismatches),
    /// ignoring any caller-reserved parameter keys (e.g. `["input", "right"]` in MCP).
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidOption`] if any non-reserved key is unknown or its JSON value
    /// fails validation.
    pub fn from_json_object(
        schema: &[OptionSpec],
        obj: &serde_json::Map<String, Value>,
        reserved_keys: &[&str],
    ) -> ToolResult<Self> {
        let mut opts = Self::from_defaults(schema);
        for (k, v) in obj {
            if reserved_keys.contains(&k.as_str()) {
                continue;
            }
            let spec = schema
                .iter()
                .find(|s| s.key == k.as_str())
                .ok_or_else(|| unknown_option_error(k, schema))?;
            let parsed = spec.parse_json(v)?;
            opts.values.insert(k.clone(), parsed);
        }
        Ok(opts)
    }

    /// Inserts or replaces an option value by key.
    pub fn insert(&mut self, key: impl Into<String>, value: OptionValue) {
        self.values.insert(key.into(), value);
    }

    /// Removes an option by key, returning its previous value if present.
    pub fn remove(&mut self, key: &str) -> Option<OptionValue> {
        self.values.remove(key)
    }

    /// Looks up a raw option value by key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&OptionValue> {
        self.values.get(key)
    }

    /// Iterates over `(key, value)` pairs in sorted key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &OptionValue)> {
        self.values.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// Returns the number of stored option entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Returns `true` if no option entries are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Returns a cloned copy of these options with all secret fields stripped according to `schema`
    /// (safe for persisting to disk in desktop configuration files).
    #[must_use]
    pub fn without_secrets(&self, schema: &[OptionSpec]) -> Self {
        let mut filtered = Self::new();
        for (k, v) in &self.values {
            let is_secret = schema.iter().any(|s| s.key == k && s.secret);
            if !is_secret {
                filtered.values.insert(k.clone(), v.clone());
            }
        }
        filtered
    }

    /// Returns the boolean value for `key`, or `fallback` if absent or of another type.
    #[must_use]
    pub fn get_bool(&self, key: &str, fallback: bool) -> bool {
        self.values
            .get(key)
            .and_then(OptionValue::as_bool)
            .unwrap_or(fallback)
    }

    /// Returns the integer value for `key`, or `fallback` if absent or of another type.
    #[must_use]
    pub fn get_i64(&self, key: &str, fallback: i64) -> i64 {
        self.values
            .get(key)
            .and_then(OptionValue::as_i64)
            .unwrap_or(fallback)
    }

    /// Returns the string value for `key`, or `fallback` if absent or of another type.
    #[must_use]
    pub fn get_str<'a>(&'a self, key: &str, fallback: &'a str) -> &'a str {
        self.values
            .get(key)
            .and_then(OptionValue::as_str)
            .unwrap_or(fallback)
    }
}

fn unknown_option_error(key: &str, schema: &[OptionSpec]) -> ToolError {
    let known: Vec<&str> = schema.iter().map(|s| s.key).collect();
    ToolError::InvalidOption {
        key: key.to_owned(),
        reason: if known.is_empty() {
            "this tool takes no options".to_owned()
        } else {
            format!("unknown option (available: {})", known.join(", "))
        },
    }
}
