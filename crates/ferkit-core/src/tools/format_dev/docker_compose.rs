//! Bidirectional `docker run` <-> `compose.yaml` Converter (`docker-compose`).

use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Converts `docker run ...` commands into clean `compose.yaml` definitions and back.
pub struct DockerComposeTool;

impl Tool for DockerComposeTool {
    fn id(&self) -> &'static str {
        "docker-compose"
    }

    fn name(&self) -> &'static str {
        "Docker Run <-> Compose"
    }

    fn summary(&self) -> &'static str {
        "Convert `docker run` commands into Docker Compose YAML and convert `compose.yaml` back to `docker run`"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["composerize", "decomposerize", "docker-run"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "docker",
            "compose",
            "container",
            "yaml",
            "devops",
            "composerize",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Direction",
            "Auto-detect `docker run` vs Compose YAML, or force direction",
            vec!["auto", "run-to-compose", "compose-to-run"],
            "auto",
        )]
    }

    fn detect(&self, input: &str) -> Confidence {
        let t = input.trim();
        if t.starts_with("docker run ") || t.starts_with("docker container run ") {
            return Confidence::new(0.92);
        }
        if t.contains("services:") && (t.contains("image:") || t.contains("ports:")) {
            return Confidence::new(0.78);
        }
        Confidence::NONE
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        match options.get_str("mode", "auto") {
            "compose-to-run" => (Some("yaml"), Some("bash")),
            "run-to-compose" => (Some("bash"), Some("yaml")),
            _ => (None, Some("yaml")),
        }
    }

    fn invert_options(&self, options: &mut ToolOptions) -> bool {
        let next = match options.get_str("mode", "auto") {
            "run-to-compose" => Some("compose-to-run"),
            "compose-to-run" => Some("run-to-compose"),
            _ => None,
        };
        if let Some(m) = next {
            options.insert("mode", crate::OptionValue::Text(m.to_owned()));
            true
        } else {
            false
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("docker run -d --name ferkit-redis -p 6379:6379 -e REDIS_PASSWORD=secret -v redis_data:/data --restart unless-stopped redis:7-alpine"))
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
        let mode_opt = options.get_str("mode", "auto");

        let mode = if mode_opt == "auto" {
            if trimmed.starts_with("docker ") || trimmed.starts_with("podman ") {
                "run-to-compose"
            } else {
                "compose-to-run"
            }
        } else {
            mode_opt
        };

        match mode {
            "run-to-compose" => run_to_compose(trimmed),
            "compose-to-run" => compose_to_run(trimmed),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn run_to_compose(cmd: &str) -> ToolResult<ToolOutput> {
    let normalized = cmd.replace("\\\r\n", " ").replace("\\\n", " ");
    let tokens = shell_split(&normalized);
    if tokens.is_empty() {
        return Err(ToolError::InvalidInput("empty docker command".to_owned()));
    }

    let mut i = 0;
    if matches!(tokens[0].as_str(), "docker" | "podman") {
        i += 1;
    }
    if tokens.get(i).map(String::as_str) == Some("container") {
        i += 1;
    }
    if tokens.get(i).map(String::as_str) == Some("run") {
        i += 1;
    }

    let mut name: Option<String> = None;
    let mut ports: Vec<String> = Vec::new();
    let mut volumes: Vec<String> = Vec::new();
    let mut env: Vec<String> = Vec::new();
    let mut env_file: Vec<String> = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    let mut restart: Option<String> = None;
    let mut network: Option<String> = None;
    let mut workdir: Option<String> = None;
    let mut user: Option<String> = None;
    let mut hostname: Option<String> = None;
    let mut entrypoint: Option<String> = None;
    let mut privileged = false;
    let mut tty = false;
    let mut stdin_open = false;
    let mut image: Option<String> = None;
    let mut command: Vec<String> = Vec::new();

    while i < tokens.len() {
        let tok = &tokens[i];
        if image.is_some() {
            command.push(tok.clone());
            i += 1;
            continue;
        }
        if !tok.starts_with('-') {
            image = Some(tok.clone());
            i += 1;
            continue;
        }

        let (flag, inline_val) = match tok.split_once('=') {
            Some((f, v)) => (f, Some(v.to_owned())),
            None => (tok.as_str(), None),
        };

        let mut next_val = || -> ToolResult<String> {
            if let Some(v) = inline_val.clone() {
                Ok(v)
            } else if i + 1 < tokens.len() {
                i += 1;
                Ok(tokens[i].clone())
            } else {
                Err(ToolError::InvalidInput(format!(
                    "flag `{flag}` expects a value"
                )))
            }
        };

        match flag {
            "-d" | "--detach" | "--rm" => {}
            "-t" | "--tty" => tty = true,
            "-i" | "--interactive" => stdin_open = true,
            "-it" | "-ti" => {
                tty = true;
                stdin_open = true;
            }
            "--privileged" => privileged = true,
            "--name" => name = Some(next_val()?),
            "-p" | "--publish" => ports.push(next_val()?),
            "-v" | "--volume" => volumes.push(next_val()?),
            "-e" | "--env" => env.push(next_val()?),
            "--env-file" => env_file.push(next_val()?),
            "-l" | "--label" => labels.push(next_val()?),
            "--restart" => restart = Some(next_val()?),
            "--network" | "--net" => network = Some(next_val()?),
            "-w" | "--workdir" => workdir = Some(next_val()?),
            "-u" | "--user" => user = Some(next_val()?),
            "-h" | "--hostname" => hostname = Some(next_val()?),
            "--entrypoint" => entrypoint = Some(next_val()?),
            _ => {
                // Skip unknown flag with possible value if next token doesn't start with '-'
                if inline_val.is_none()
                    && i + 1 < tokens.len()
                    && !tokens[i + 1].starts_with('-')
                    && i + 2 < tokens.len()
                {
                    i += 1;
                }
            }
        }
        i += 1;
    }

    let image = image.ok_or_else(|| {
        ToolError::InvalidInput(
            "could not find container image name in `docker run` command".to_owned(),
        )
    })?;

    let service_key = name.clone().unwrap_or_else(|| {
        image
            .rsplit('/')
            .next()
            .unwrap_or("app")
            .split(':')
            .next()
            .unwrap_or("app")
            .to_owned()
    });

    let mut svc = Map::new();
    svc.insert("image".to_owned(), Value::String(image.clone()));
    if let Some(cn) = name {
        svc.insert("container_name".to_owned(), Value::String(cn));
    }
    if let Some(r) = restart {
        svc.insert("restart".to_owned(), Value::String(r));
    }
    if let Some(h) = hostname {
        svc.insert("hostname".to_owned(), Value::String(h));
    }
    if let Some(u) = user {
        svc.insert("user".to_owned(), Value::String(u));
    }
    if let Some(w) = workdir {
        svc.insert("working_dir".to_owned(), Value::String(w));
    }
    if let Some(ep) = entrypoint {
        svc.insert("entrypoint".to_owned(), Value::String(ep));
    }
    if privileged {
        svc.insert("privileged".to_owned(), Value::Bool(true));
    }
    if tty {
        svc.insert("tty".to_owned(), Value::Bool(true));
    }
    if stdin_open {
        svc.insert("stdin_open".to_owned(), Value::Bool(true));
    }
    if !ports.is_empty() {
        svc.insert(
            "ports".to_owned(),
            Value::Array(ports.into_iter().map(Value::String).collect()),
        );
    }
    if !env.is_empty() {
        svc.insert(
            "environment".to_owned(),
            Value::Array(env.into_iter().map(Value::String).collect()),
        );
    }
    if !env_file.is_empty() {
        svc.insert(
            "env_file".to_owned(),
            Value::Array(env_file.into_iter().map(Value::String).collect()),
        );
    }
    if !volumes.is_empty() {
        svc.insert(
            "volumes".to_owned(),
            Value::Array(volumes.into_iter().map(Value::String).collect()),
        );
    }
    if !labels.is_empty() {
        svc.insert(
            "labels".to_owned(),
            Value::Array(labels.into_iter().map(Value::String).collect()),
        );
    }
    if let Some(ref net) = network {
        if net == "host" || net == "none" || net == "bridge" {
            svc.insert("network_mode".to_owned(), Value::String(net.clone()));
        } else {
            svc.insert("networks".to_owned(), json!([net]));
        }
    }
    if !command.is_empty() {
        svc.insert(
            "command".to_owned(),
            Value::Array(command.into_iter().map(Value::String).collect()),
        );
    }

    let mut services = Map::new();
    services.insert(service_key.clone(), Value::Object(svc));
    let mut root = Map::new();
    root.insert("services".to_owned(), Value::Object(services));
    if let Some(ref net) = network {
        if net != "host" && net != "none" && net != "bridge" {
            let mut nets = Map::new();
            nets.insert(net.clone(), json!({ "external": true }));
            root.insert("networks".to_owned(), Value::Object(nets));
        }
    }

    let yaml = serde_yaml_ng::to_string(&Value::Object(root.clone()))
        .map_err(|e| ToolError::Execution(format!("YAML serialize error: {e}")))?;

    Ok(ToolOutput::with_structured(
        yaml.trim_end().to_owned(),
        json!({ "mode": "run-to-compose", "service": service_key, "image": image }),
    ))
}

fn compose_to_run(yaml_src: &str) -> ToolResult<ToolOutput> {
    let doc: Value = serde_yaml_ng::from_str(yaml_src)
        .map_err(|e| ToolError::InvalidInput(format!("invalid Compose YAML: {e}")))?;
    let services = doc
        .get("services")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            ToolError::InvalidInput(
                "Compose YAML must contain a top-level `services:` mapping".to_owned(),
            )
        })?;

    let mut commands = Vec::new();
    for (svc_name, cfg) in services {
        let Some(obj) = cfg.as_object() else {
            continue;
        };
        let image = obj
            .get("image")
            .and_then(Value::as_str)
            .unwrap_or("<build-image>");
        let mut parts = vec!["docker run -d".to_owned()];

        let cname = obj
            .get("container_name")
            .and_then(Value::as_str)
            .unwrap_or(svc_name);
        parts.push(format!("--name {}", shell_quote(cname)));

        if let Some(r) = obj.get("restart").and_then(Value::as_str) {
            parts.push(format!("--restart {}", shell_quote(r)));
        }
        if let Some(h) = obj.get("hostname").and_then(Value::as_str) {
            parts.push(format!("-h {}", shell_quote(h)));
        }
        if let Some(u) = obj.get("user").and_then(Value::as_str) {
            parts.push(format!("-u {}", shell_quote(u)));
        }
        if let Some(w) = obj.get("working_dir").and_then(Value::as_str) {
            parts.push(format!("-w {}", shell_quote(w)));
        }
        if obj.get("privileged").and_then(Value::as_bool) == Some(true) {
            parts.push("--privileged".to_owned());
        }
        if obj.get("tty").and_then(Value::as_bool) == Some(true) {
            parts.push("-t".to_owned());
        }
        if obj.get("stdin_open").and_then(Value::as_bool) == Some(true) {
            parts.push("-i".to_owned());
        }
        if let Some(net) = obj.get("network_mode").and_then(Value::as_str) {
            parts.push(format!("--network {}", shell_quote(net)));
        } else if let Some(nets) = obj.get("networks").and_then(Value::as_array) {
            if let Some(first) = nets.first().and_then(Value::as_str) {
                parts.push(format!("--network {}", shell_quote(first)));
            }
        }
        if let Some(ports) = obj.get("ports").and_then(Value::as_array) {
            for p in ports {
                if let Some(s) = p.as_str() {
                    parts.push(format!("-p {}", shell_quote(s)));
                } else if let Some(n) = p.as_i64() {
                    parts.push(format!("-p {n}:{n}"));
                }
            }
        }
        match obj.get("environment") {
            Some(Value::Array(arr)) => {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        parts.push(format!("-e {}", shell_quote(s)));
                    }
                }
            }
            Some(Value::Object(map)) => {
                for (k, v) in map {
                    let val_str = match v {
                        Value::String(s) => s.clone(),
                        Value::Null => String::new(),
                        other => other.to_string(),
                    };
                    parts.push(format!("-e {}", shell_quote(&format!("{k}={val_str}"))));
                }
            }
            _ => {}
        }
        if let Some(vols) = obj.get("volumes").and_then(Value::as_array) {
            for v in vols {
                if let Some(s) = v.as_str() {
                    parts.push(format!("-v {}", shell_quote(s)));
                }
            }
        }
        if let Some(ep) = obj.get("entrypoint").and_then(Value::as_str) {
            parts.push(format!("--entrypoint {}", shell_quote(ep)));
        }
        parts.push(shell_quote(image));
        match obj.get("command") {
            Some(Value::String(s)) => parts.push(s.clone()),
            Some(Value::Array(arr)) => {
                for arg in arr {
                    if let Some(s) = arg.as_str() {
                        parts.push(shell_quote(s));
                    }
                }
            }
            _ => {}
        }

        commands.push(parts.join(" \\\n  "));
    }

    if commands.is_empty() {
        return Err(ToolError::InvalidInput(
            "no services found in Compose YAML".to_owned(),
        ));
    }

    let text = commands.join("\n\n");
    Ok(ToolOutput::with_structured(
        text,
        json!({ "mode": "compose-to-run", "service_count": commands.len(), "commands": commands }),
    ))
}

fn shell_split(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if c == '\\' && q == '"' {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            } else {
                cur.push(c);
            }
        } else if c == '\'' || c == '"' {
            quote = Some(c);
        } else if c == '\\' {
            if let Some(next) = chars.next() {
                cur.push(next);
            }
        } else if c.is_whitespace() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn shell_quote(s: &str) -> String {
    if s.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b':' | b'=' | b'@')
    }) {
        s.to_owned()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}
