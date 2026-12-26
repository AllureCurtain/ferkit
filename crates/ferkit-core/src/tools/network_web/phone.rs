use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use phonenumbers_rs::format::{format_number, PhoneNumberFormat as Style};
use phonenumbers_rs::validation::{is_valid_number, region_code_for_number};
use serde_json::json;

pub struct PhoneFormat;
impl Tool for PhoneFormat {
    fn id(&self) -> &'static str {
        "phone-format"
    }
    fn name(&self) -> &'static str {
        "Phone Number Format"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }
    fn summary(&self) -> &'static str {
        "Parse international and regional numbers with extensions and validate offline"
    }
    fn keywords(&self) -> &'static [&'static str] {
        &["telephone", "e164", "rfc3966", "libphonenumber"]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::text_opt(
                "region",
                "Region",
                "ISO country code for national numbers",
                "GB",
            ),
            OptionSpec::select_opt(
                "format",
                "Format",
                "Telephone number format",
                vec!["e164", "national", "international", "rfc3966", "json"],
                "international",
            ),
        ]
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("020 8366 1177 ext. 42"))
    }
    fn execute(
        &self,
        input: &ToolInput,
        o: &ToolOptions,
        c: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        c.check()?;
        let region = o.get_str("region", "GB").trim().to_ascii_uppercase();
        let phone = phonenumbers_rs::parse(input.try_borrow_text()?.trim(), Some(&region), false)
            .map_err(|e| ToolError::InvalidInput(e.to_string()))?;
        let data = json!({"valid":is_valid_number(&phone),"region":region_code_for_number(&phone),"extension":phone.extension,
            "international":format_number(&phone,Style::International),"national":format_number(&phone,Style::National),
            "e164":format_number(&phone,Style::E164),"rfc3966":format_number(&phone,Style::Rfc3966)});
        let format = o.get_str("format", "international");
        let text = if format == "json" {
            serde_json::to_string_pretty(&data).map_err(|e| ToolError::Execution(e.to_string()))?
        } else {
            data[format].as_str().unwrap_or_default().to_owned()
        };
        Ok(ToolOutput::with_structured(text, data))
    }
}
