//! Math & Bitwise Evaluator, IEEE-754 Float Inspector, Unit/Roman Converter & Date Diff (`math-bitwise`).

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Evaluates math & bitwise expressions, inspects IEEE-754 float bits, converts storage/bandwidth/
/// CSS/temperature/Roman units, or computes date/time durations.
pub struct MathBitwiseTool;

impl Tool for MathBitwiseTool {
    fn id(&self) -> &'static str {
        "math-bitwise"
    }

    fn name(&self) -> &'static str {
        "Math / Bitwise / IEEE-754 / Units / Date Diff"
    }

    fn summary(&self) -> &'static str {
        "Evaluate math & bitwise expressions, inspect IEEE-754 floats, convert bytes/units/Roman, or diff dates"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["calc", "bitwise", "ieee754", "units", "roman", "date-diff"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "math",
            "calc",
            "bitwise",
            "ieee754",
            "float",
            "bytes",
            "kb",
            "mib",
            "temperature",
            "roman",
            "date-diff",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Mode",
            "Calculator, IEEE-754 inspector, storage/unit converter, Roman numerals, or date difference",
            vec![
                "expr",
                "bitwise",
                "ieee754",
                "storage",
                "temperature",
                "css-units",
                "roman",
                "date-diff",
            ],
            "expr",
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("(2^10 + sqrt(144)) * 3.5"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_to_text()?;
        let trimmed = raw.trim();
        let mode = options.get_str("mode", "expr");

        match mode {
            "expr" => eval_math_expr(trimmed),
            "bitwise" => eval_bitwise_expr(trimmed),
            "ieee754" => inspect_ieee754(trimmed),
            "storage" => convert_storage(trimmed),
            "temperature" => convert_temperature(trimmed),
            "css-units" => convert_css_units(trimmed),
            "roman" => convert_roman(trimmed),
            "date-diff" => compute_date_diff(trimmed),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

// --- Recursive-descent floating-point math evaluator ---

fn eval_math_expr(expr: &str) -> ToolResult<ToolOutput> {
    if expr.is_empty() {
        return Err(ToolError::InvalidInput("empty expression".to_owned()));
    }
    let mut parser = MathParser {
        bytes: expr.as_bytes(),
        pos: 0,
    };
    let val = parser.parse_add_sub()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(ToolError::InvalidInput(format!(
            "unexpected trailing token `{}`",
            &expr[parser.pos..]
        )));
    }
    let formatted = if val.fract() == 0.0 && val.abs() < 1e15 {
        format!("{:.0}", val)
    } else {
        format!("{val}")
    };
    let structured = json!({
        "expression": expr,
        "result": val,
        "formatted": formatted,
    });
    Ok(ToolOutput::with_structured(
        format!("{expr} = {formatted}"),
        structured,
    ))
}

struct MathParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MathParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_add_sub(&mut self) -> ToolResult<f64> {
        let mut lhs = self.parse_mul_div()?;
        while let Some(op) = self.peek() {
            if op == b'+' || op == b'-' {
                self.pos += 1;
                let rhs = self.parse_mul_div()?;
                lhs = if op == b'+' { lhs + rhs } else { lhs - rhs };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_mul_div(&mut self) -> ToolResult<f64> {
        let mut lhs = self.parse_power()?;
        while let Some(op) = self.peek() {
            if matches!(op, b'*' | b'/' | b'%') {
                self.pos += 1;
                let rhs = self.parse_power()?;
                lhs = match op {
                    b'*' => lhs * rhs,
                    b'/' => {
                        if rhs == 0.0 {
                            return Err(ToolError::InvalidInput("division by zero".to_owned()));
                        }
                        lhs / rhs
                    }
                    _ => lhs % rhs,
                };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_power(&mut self) -> ToolResult<f64> {
        let base = self.parse_unary()?;
        if self.peek() == Some(b'^') {
            self.pos += 1;
            let exp = self.parse_power()?;
            Ok(base.powf(exp))
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> ToolResult<f64> {
        match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                Ok(-self.parse_unary()?)
            }
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> ToolResult<f64> {
        self.skip_ws();
        let Some(&b) = self.bytes.get(self.pos) else {
            return Err(ToolError::InvalidInput(
                "unexpected end of expression".to_owned(),
            ));
        };
        if b == b'(' {
            self.pos += 1;
            let v = self.parse_add_sub()?;
            if self.peek() != Some(b')') {
                return Err(ToolError::InvalidInput("missing closing `)`".to_owned()));
            }
            self.pos += 1;
            return Ok(v);
        }
        if b.is_ascii_alphabetic() {
            let start = self.pos;
            while self.pos < self.bytes.len()
                && (self.bytes[self.pos].is_ascii_alphanumeric() || self.bytes[self.pos] == b'_')
            {
                self.pos += 1;
            }
            let ident = std::str::from_utf8(&self.bytes[start..self.pos])
                .unwrap_or("")
                .to_ascii_lowercase();
            match ident.as_str() {
                "pi" => return Ok(std::f64::consts::PI),
                "e" => return Ok(std::f64::consts::E),
                _ => {}
            }
            if self.peek() != Some(b'(') {
                return Err(ToolError::InvalidInput(format!(
                    "unknown identifier `{ident}`"
                )));
            }
            self.pos += 1;
            let arg = self.parse_add_sub()?;
            if self.peek() != Some(b')') {
                return Err(ToolError::InvalidInput(format!(
                    "missing `)` after `{ident}(...`"
                )));
            }
            self.pos += 1;
            return match ident.as_str() {
                "sqrt" => Ok(arg.sqrt()),
                "abs" => Ok(arg.abs()),
                "sin" => Ok(arg.sin()),
                "cos" => Ok(arg.cos()),
                "tan" => Ok(arg.tan()),
                "ln" => Ok(arg.ln()),
                "log2" => Ok(arg.log2()),
                "log10" | "log" => Ok(arg.log10()),
                "floor" => Ok(arg.floor()),
                "ceil" => Ok(arg.ceil()),
                "round" => Ok(arg.round()),
                other => Err(ToolError::InvalidInput(format!(
                    "unsupported function `{other}`"
                ))),
            };
        }
        self.parse_number()
    }

    fn parse_number(&mut self) -> ToolResult<f64> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes[start..].starts_with(b"0x") || self.bytes[start..].starts_with(b"0X") {
            self.pos += 2;
            let hex_start = self.pos;
            while self.pos < self.bytes.len()
                && (self.bytes[self.pos].is_ascii_hexdigit() || self.bytes[self.pos] == b'_')
            {
                self.pos += 1;
            }
            let s = std::str::from_utf8(&self.bytes[hex_start..self.pos])
                .unwrap_or("")
                .replace('_', "");
            let n = u64::from_str_radix(&s, 16)
                .map_err(|_| ToolError::InvalidInput(format!("invalid hex literal `0x{s}`")))?;
            return Ok(n as f64);
        }
        if self.bytes[start..].starts_with(b"0b") || self.bytes[start..].starts_with(b"0B") {
            self.pos += 2;
            let bin_start = self.pos;
            while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'0' | b'1' | b'_')
            {
                self.pos += 1;
            }
            let s = std::str::from_utf8(&self.bytes[bin_start..self.pos])
                .unwrap_or("")
                .replace('_', "");
            let n = u64::from_str_radix(&s, 2)
                .map_err(|_| ToolError::InvalidInput(format!("invalid binary literal `0b{s}`")))?;
            return Ok(n as f64);
        }
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_digit()
                || self.bytes[self.pos] == b'.'
                || self.bytes[self.pos] == b'_')
        {
            self.pos += 1;
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .unwrap_or("")
            .replace('_', "");
        s.parse::<f64>()
            .map_err(|_| ToolError::InvalidInput(format!("invalid number `{s}`")))
    }
}

// --- 64-bit integer bitwise evaluator ---

fn eval_bitwise_expr(expr: &str) -> ToolResult<ToolOutput> {
    if expr.is_empty() {
        return Err(ToolError::InvalidInput(
            "empty bitwise expression".to_owned(),
        ));
    }
    let mut p = BitParser {
        bytes: expr.as_bytes(),
        pos: 0,
    };
    let val = p.parse_or()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err(ToolError::InvalidInput(format!(
            "unexpected trailing token `{}`",
            &expr[p.pos..]
        )));
    }
    let signed = val as i64;
    let structured = json!({
        "expression": expr,
        "u64": val,
        "i64": signed,
        "hex": format!("0x{val:x}"),
        "hex_padded_64": format!("0x{val:016x}"),
        "octal": format!("0o{val:o}"),
        "binary": format!("0b{val:b}"),
        "popcount": val.count_ones(),
    });
    let text = serde_json::to_string_pretty(&structured)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, structured))
}

struct BitParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> BitParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_or(&mut self) -> ToolResult<u64> {
        let mut lhs = self.parse_xor()?;
        while self.peek() == Some(b'|') {
            self.pos += 1;
            lhs |= self.parse_xor()?;
        }
        Ok(lhs)
    }

    fn parse_xor(&mut self) -> ToolResult<u64> {
        let mut lhs = self.parse_and()?;
        while self.peek() == Some(b'^') {
            self.pos += 1;
            lhs ^= self.parse_and()?;
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> ToolResult<u64> {
        let mut lhs = self.parse_shift()?;
        while self.peek() == Some(b'&') {
            self.pos += 1;
            lhs &= self.parse_shift()?;
        }
        Ok(lhs)
    }

    fn parse_shift(&mut self) -> ToolResult<u64> {
        let mut lhs = self.parse_add()?;
        loop {
            self.skip_ws();
            if self.bytes[self.pos..].starts_with(b"<<") {
                self.pos += 2;
                let rhs = self.parse_add()?;
                lhs = lhs.wrapping_shl(rhs as u32);
            } else if self.bytes[self.pos..].starts_with(b">>") {
                self.pos += 2;
                let rhs = self.parse_add()?;
                lhs = lhs.wrapping_shr(rhs as u32);
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> ToolResult<u64> {
        let mut lhs = self.parse_mul()?;
        while let Some(op) = self.peek() {
            if op == b'+' {
                self.pos += 1;
                lhs = lhs.wrapping_add(self.parse_mul()?);
            } else if op == b'-' {
                self.pos += 1;
                lhs = lhs.wrapping_sub(self.parse_mul()?);
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> ToolResult<u64> {
        let mut lhs = self.parse_unary()?;
        while let Some(op) = self.peek() {
            if op == b'*' {
                self.pos += 1;
                lhs = lhs.wrapping_mul(self.parse_unary()?);
            } else if op == b'/' {
                self.pos += 1;
                let rhs = self.parse_unary()?;
                if rhs == 0 {
                    return Err(ToolError::InvalidInput("division by zero".to_owned()));
                }
                lhs /= rhs;
            } else if op == b'%' {
                self.pos += 1;
                let rhs = self.parse_unary()?;
                if rhs == 0 {
                    return Err(ToolError::InvalidInput("modulo by zero".to_owned()));
                }
                lhs %= rhs;
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> ToolResult<u64> {
        match self.peek() {
            Some(b'~') | Some(b'!') => {
                self.pos += 1;
                Ok(!self.parse_unary()?)
            }
            Some(b'-') => {
                self.pos += 1;
                Ok(self.parse_unary()?.wrapping_neg())
            }
            Some(b'(') => {
                self.pos += 1;
                let v = self.parse_or()?;
                if self.peek() != Some(b')') {
                    return Err(ToolError::InvalidInput("missing closing `)`".to_owned()));
                }
                self.pos += 1;
                Ok(v)
            }
            _ => self.parse_int(),
        }
    }

    fn parse_int(&mut self) -> ToolResult<u64> {
        self.skip_ws();
        let start = self.pos;
        let (radix, prefix_len) = if self.bytes[start..].starts_with(b"0x")
            || self.bytes[start..].starts_with(b"0X")
        {
            (16, 2)
        } else if self.bytes[start..].starts_with(b"0b") || self.bytes[start..].starts_with(b"0B") {
            (2, 2)
        } else if self.bytes[start..].starts_with(b"0o") || self.bytes[start..].starts_with(b"0O") {
            (8, 2)
        } else {
            (10, 0)
        };
        self.pos += prefix_len;
        let num_start = self.pos;
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_hexdigit() || self.bytes[self.pos] == b'_')
        {
            self.pos += 1;
        }
        let s = std::str::from_utf8(&self.bytes[num_start..self.pos])
            .unwrap_or("")
            .replace('_', "");
        u64::from_str_radix(&s, radix)
            .map_err(|_| ToolError::InvalidInput(format!("invalid integer literal `{s}`")))
    }
}

// --- IEEE-754 f32 & f64 bit inspector ---

fn inspect_ieee754(raw: &str) -> ToolResult<ToolOutput> {
    let val_f64: f64 = if let Some(h) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        if h.len() <= 8 {
            let bits = u32::from_str_radix(h, 16).map_err(|_| {
                ToolError::InvalidInput(format!("invalid 32-bit hex float `{raw}`"))
            })?;
            f64::from(f32::from_bits(bits))
        } else {
            let bits = u64::from_str_radix(h, 16).map_err(|_| {
                ToolError::InvalidInput(format!("invalid 64-bit hex float `{raw}`"))
            })?;
            f64::from_bits(bits)
        }
    } else {
        raw.parse::<f64>().map_err(|_| {
            ToolError::InvalidInput(format!("invalid floating-point number `{raw}`"))
        })?
    };

    let f32_val = val_f64 as f32;
    let b32 = f32_val.to_bits();
    let s32 = (b32 >> 31) & 1;
    let e32 = ((b32 >> 23) & 0xff) as i32;
    let m32 = b32 & 0x007f_ffff;

    let b64 = val_f64.to_bits();
    let s64 = (b64 >> 63) & 1;
    let e64 = ((b64 >> 52) & 0x7ff) as i32;
    let m64 = b64 & 0x000f_ffff_ffff_ffff;

    let structured = json!({
        "input": raw,
        "f32": {
            "value": format!("{f32_val}"),
            "hex": format!("0x{b32:08x}"),
            "binary": format!("{s32} {:08b} {:023b}", e32, m32),
            "sign_bit": s32,
            "exponent_raw": e32,
            "exponent_unbiased": e32 - 127,
            "mantissa_hex": format!("0x{m32:06x}"),
        },
        "f64": {
            "value": format!("{val_f64}"),
            "hex": format!("0x{b64:016x}"),
            "binary": format!("{s64} {:011b} {:052b}", e64, m64),
            "sign_bit": s64,
            "exponent_raw": e64,
            "exponent_unbiased": e64 - 1023,
            "mantissa_hex": format!("0x{m64:013x}"),
        }
    });
    let text = serde_json::to_string_pretty(&structured)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, structured))
}

// --- Storage / Bandwidth unit converter ---

pub(super) fn storage_bytes(raw: &str) -> ToolResult<f64> {
    let clean = raw.trim();
    let split_idx = clean
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '_' || c == '-'))
        .unwrap_or(clean.len());
    let num_str = clean[..split_idx].trim().replace('_', "");
    let unit = clean[split_idx..].trim().to_ascii_lowercase();
    let num: f64 = num_str.parse().map_err(|_| {
        ToolError::InvalidInput(format!(
            "expected `<number> <unit>` (e.g. `1.5 GiB`, `256 MB`, `100 Mbps`), got `{raw}`"
        ))
    })?;

    let bytes: f64 = match unit.as_str() {
        "" | "b" | "byte" | "bytes" => num,
        "bit" | "bits" => num / 8.0,
        "kb" => num * 1e3,
        "mb" => num * 1e6,
        "gb" => num * 1e9,
        "tb" => num * 1e12,
        "pb" => num * 1e15,
        "kib" => num * 1024.0,
        "mib" => num * 1024.0_f64.powi(2),
        "gib" => num * 1024.0_f64.powi(3),
        "tib" => num * 1024.0_f64.powi(4),
        "pib" => num * 1024.0_f64.powi(5),
        "kbps" => num * 1e3 / 8.0,
        "mbps" => num * 1e6 / 8.0,
        "gbps" => num * 1e9 / 8.0,
        other => {
            return Err(ToolError::InvalidInput(format!(
                "unrecognized storage unit `{other}` (supported: B, KB/MB/GB/TB, KiB/MiB/GiB/TiB, Kbps/Mbps/Gbps)"
            )));
        }
    };

    Ok(bytes)
}

fn convert_storage(raw: &str) -> ToolResult<ToolOutput> {
    let bytes = storage_bytes(raw)?;
    let structured = json!({
        "bits": bytes * 8.0,
        "bytes": bytes,
        "KB_si": bytes / 1e3,
        "MB_si": bytes / 1e6,
        "GB_si": bytes / 1e9,
        "TB_si": bytes / 1e12,
        "KiB_iec": bytes / 1024.0,
        "MiB_iec": bytes / 1024.0_f64.powi(2),
        "GiB_iec": bytes / 1024.0_f64.powi(3),
        "TiB_iec": bytes / 1024.0_f64.powi(4),
        "Mbps_per_sec": (bytes * 8.0) / 1e6,
    });
    let text = serde_json::to_string_pretty(&structured)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, structured))
}

fn convert_temperature(raw: &str) -> ToolResult<ToolOutput> {
    let clean = raw.trim().replace('°', "");
    let split_idx = clean
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(clean.len());
    let num: f64 = clean[..split_idx]
        .trim()
        .parse()
        .map_err(|_| ToolError::InvalidInput(format!("expected `<number> C|F|K` (got `{raw}`)")))?;
    let unit = clean[split_idx..].trim().to_ascii_uppercase();
    let celsius = match unit.as_str() {
        "" | "C" => num,
        "F" => (num - 32.0) * 5.0 / 9.0,
        "K" => num - 273.15,
        other => {
            return Err(ToolError::InvalidInput(format!(
                "unsupported temperature unit `{other}` (use C, F, or K)"
            )));
        }
    };
    let fahrenheit = celsius * 9.0 / 5.0 + 32.0;
    let kelvin = celsius + 273.15;
    let structured = json!({
        "celsius": (celsius * 100.0).round() / 100.0,
        "fahrenheit": (fahrenheit * 100.0).round() / 100.0,
        "kelvin": (kelvin * 100.0).round() / 100.0,
    });
    let text = format!(
        "Celsius    : {:.2} °C\nFahrenheit : {:.2} °F\nKelvin     : {:.2} K",
        celsius, fahrenheit, kelvin
    );
    Ok(ToolOutput::with_structured(text, structured))
}

fn convert_css_units(raw: &str) -> ToolResult<ToolOutput> {
    let clean = raw.trim();
    let split_idx = clean
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(clean.len());
    let num: f64 = clean[..split_idx].trim().parse().map_err(|_| {
        ToolError::InvalidInput(format!("expected `<number> px|rem|em|pt` (got `{raw}`)"))
    })?;
    let unit = clean[split_idx..].trim().to_ascii_lowercase();
    let base_px = 16.0f64;
    let px = match unit.as_str() {
        "" | "px" => num,
        "rem" | "em" => num * base_px,
        "pt" => num * (96.0 / 72.0),
        other => {
            return Err(ToolError::InvalidInput(format!(
                "unsupported CSS unit `{other}` (use px, rem, em, pt)"
            )));
        }
    };
    let structured = json!({
        "base_font_px": base_px,
        "px": px,
        "rem": px / base_px,
        "pt": px * (72.0 / 96.0),
        "tailwind_spacing": px / 4.0,
    });
    let text = serde_json::to_string_pretty(&structured)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, structured))
}

fn convert_roman(raw: &str) -> ToolResult<ToolOutput> {
    let t = raw.trim();
    if let Ok(n) = t.parse::<u32>() {
        if n == 0 || n > 3999 {
            return Err(ToolError::InvalidInput(
                "Roman numerals require an integer in 1..=3999".to_owned(),
            ));
        }
        let roman = to_roman(n);
        return Ok(ToolOutput::with_structured(
            roman.clone(),
            json!({ "arabic": n, "roman": roman }),
        ));
    }
    let arabic = from_roman(t)?;
    Ok(ToolOutput::with_structured(
        arabic.to_string(),
        json!({ "roman": t.to_ascii_uppercase(), "arabic": arabic }),
    ))
}

fn to_roman(mut n: u32) -> String {
    const TABLE: &[(u32, &str)] = &[
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for &(v, sym) in TABLE {
        while n >= v {
            out.push_str(sym);
            n -= v;
        }
    }
    out
}

fn from_roman(s: &str) -> ToolResult<u32> {
    let val_of = |c: char| -> Option<u32> {
        match c.to_ascii_uppercase() {
            'I' => Some(1),
            'V' => Some(5),
            'X' => Some(10),
            'L' => Some(50),
            'C' => Some(100),
            'D' => Some(500),
            'M' => Some(1000),
            _ => None,
        }
    };
    let chars: Vec<char> = s.chars().collect();
    if chars.is_empty() {
        return Err(ToolError::InvalidInput("empty Roman numeral".to_owned()));
    }
    let mut total = 0u32;
    for i in 0..chars.len() {
        let cur = val_of(chars[i]).ok_or_else(|| {
            ToolError::InvalidInput(format!("invalid Roman digit `{}`", chars[i]))
        })?;
        let next = chars.get(i + 1).and_then(|&c| val_of(c)).unwrap_or(0);
        if cur < next {
            total = total.saturating_sub(cur);
        } else {
            total += cur;
        }
    }
    Ok(total)
}

fn compute_date_diff(raw: &str) -> ToolResult<ToolOutput> {
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.len() < 2 {
        return Err(ToolError::InvalidInput(
            "provide two dates/timestamps on separate lines (e.g. `2026-01-01` and `2026-12-31`)"
                .to_owned(),
        ));
    }
    let a = parse_flex_datetime(lines[0])?;
    let b = parse_flex_datetime(lines[1])?;
    let delta = b.signed_duration_since(a);
    let total_secs = delta.num_seconds();
    let abs_secs = total_secs.unsigned_abs();
    let days = abs_secs / 86_400;
    let hours = (abs_secs % 86_400) / 3_600;
    let mins = (abs_secs % 3_600) / 60;
    let secs = abs_secs % 60;
    let sign = if total_secs < 0 { "-" } else { "" };

    let structured = json!({
        "start": a.to_rfc3339(),
        "end": b.to_rfc3339(),
        "total_seconds": total_secs,
        "total_minutes": delta.num_minutes(),
        "total_hours": delta.num_hours(),
        "total_days": delta.num_days(),
        "total_weeks": (delta.num_days() as f64) / 7.0,
        "human": format!("{sign}{days}d {hours}h {mins}m {secs}s"),
    });
    let text = serde_json::to_string_pretty(&structured)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, structured))
}

fn parse_flex_datetime(s: &str) -> ToolResult<DateTime<Utc>> {
    if s.eq_ignore_ascii_case("now") {
        return Ok(Utc::now());
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Ok(dt.with_timezone(&Utc));
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        return Ok(ndt.and_utc());
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Ok(d.and_hms_opt(0, 0, 0).expect("valid midnight").and_utc());
    }
    Err(ToolError::InvalidInput(format!(
        "could not parse date/timestamp `{s}` (use ISO-8601, `YYYY-MM-DD`, or `now`)"
    )))
}
