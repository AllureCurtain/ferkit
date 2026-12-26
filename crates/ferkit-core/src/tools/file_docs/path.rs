use super::files::invalid;
use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolInput, ToolOptions, ToolOutput,
    ToolResult, ToolSample,
};

pub(super) struct PathConvert;
impl Tool for PathConvert {
    fn id(&self) -> &'static str {
        "path-convert"
    }
    fn name(&self) -> &'static str {
        "Path Converter"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::FileDocs
    }
    fn summary(&self) -> &'static str {
        "Convert Windows drives, UNC shares, Unix paths and file URIs without accessing the filesystem"
    }
    fn keywords(&self) -> &'static [&'static str] {
        &["path", "uri", "unc", "windows", "unix"]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "to",
            "To",
            "Target path syntax",
            vec!["windows", "unix", "file-uri", "unc"],
            "file-uri",
        )]
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(r"C:\文档\FerKit 100%.txt"))
    }
    fn execute(
        &self,
        input: &ToolInput,
        o: &ToolOptions,
        c: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        c.check()?;
        let text = input.try_borrow_text()?;
        let raw = text.trim_end_matches(['\r', '\n']);
        if raw.is_empty() || raw.contains('\0') {
            return Err(invalid("Expected a path"));
        }
        let mut path = if raw
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("file://"))
        {
            let rest = &raw[7..];
            if rest.contains(['?', '#']) {
                return Err(invalid("Encode ? and # inside file URIs"));
            }
            let mut components = Vec::new();
            for part in rest.split('/') {
                let decoded = urlencoding::decode(part).map_err(invalid)?;
                if decoded.contains(['/', '\\', '\0']) {
                    return Err(invalid("Invalid encoded path component"));
                }
                components.push(decoded);
            }
            if components[0].eq_ignore_ascii_case("localhost") {
                components[0] = "".into();
            }
            let decoded = components.join("/");
            if decoded.starts_with('/') {
                decoded
            } else {
                format!("//{decoded}")
            }
        } else {
            raw.replace('\\', "/")
        };
        let drive = |s: &str| {
            s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && s.get(1..3) == Some(":/")
        };
        if path.strip_prefix('/').is_some_and(drive) {
            path.remove(0);
        }
        let unc = path.starts_with("//");
        let result = match o.get_str("to", "file-uri") {
            "unc" if !unc => return Err(invalid("UNC requires a server and share")),
            "windows" | "unc" => path.replace('/', "\\"),
            "unix" => path,
            _ => {
                if !path.starts_with('/') && !drive(&path) {
                    return Err(invalid("File URIs require absolute paths"));
                }
                let mut uri = if unc {
                    String::from("file:")
                } else if drive(&path) {
                    String::from("file:///")
                } else {
                    String::from("file://")
                };
                for (i, part) in path.split('/').enumerate() {
                    if i > 0 {
                        uri.push('/');
                    }
                    if i == 0 && drive(&path) {
                        uri.push_str(part);
                    } else {
                        uri.push_str(&urlencoding::encode(part));
                    }
                }
                uri
            }
        };
        Ok(ToolOutput::text(result))
    }
}
