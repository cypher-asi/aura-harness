//! Tool summary formatting helpers.

/// What a tool call did, as a short phrase: `Read main.rs L1-80`,
/// `Grepped TODO in src`, `Ran cargo test`. While the args are still
/// streaming in, the label is built from the fields that have arrived;
/// it is empty until one has.
pub fn format_tool_label(tool_name: &str, args_json: &str) -> String {
    format_tool_label_of(tool_name, &ToolArgs::parse(args_json))
}

/// A tool call's arguments, parsed once for everything drawn from them:
/// they can run to hundreds of KB while a file's content streams in.
#[derive(Debug, Clone)]
pub struct ToolArgs {
    /// The arguments as [`parse_tool_args`] reads them
    pub value: serde_json::Value,
    /// Whether they are a whole JSON value rather than a streaming prefix
    pub complete: bool,
}

impl ToolArgs {
    /// Parse `args_json`, whole or still streaming in.
    #[must_use]
    pub fn parse(args_json: &str) -> Self {
        match serde_json::from_str(args_json) {
            Ok(value) => Self {
                value,
                complete: true,
            },
            Err(_) => Self {
                value: serde_json::Value::Object(complete_string_fields(args_json)),
                complete: false,
            },
        }
    }
}

/// [`format_tool_label`] from arguments already parsed.
#[must_use]
pub fn format_tool_label_of(tool_name: &str, parsed: &ToolArgs) -> String {
    let args = &parsed.value;
    if args.as_object().is_some_and(serde_json::Map::is_empty) && !parsed.complete {
        return String::new();
    }
    match tool_name {
        "read_file" => read_file_label(args),
        "write_file" => file_label(args, "Wrote"),
        "edit_file" => file_label(args, "Edited"),
        "delete_file" => file_label(args, "Deleted"),
        "stat_file" => file_label(args, "Checked"),
        "list_files" => format!("Listed {}", arg_text(args, "path").unwrap_or(".")),
        "search_code" => search_code_label(args),
        "find_files" => in_path_label(
            args,
            format!("Found {}", arg_text(args, "pattern").unwrap_or_default()),
        ),
        "run_command" => format!("Ran {}", format_tool_summary_from_value(tool_name, args)),
        "task" => task_label(args),
        _ => other_tool_label(tool_name, args),
    }
}

/// The non-empty string argument `key`.
fn arg_text<'a>(args: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
}

/// `verb` followed by the file name of the `path` argument, if any.
fn file_label(args: &serde_json::Value, verb: &str) -> String {
    match arg_text(args, "path") {
        Some(path) => format!("{verb} {}", file_name(path)),
        None => verb.to_string(),
    }
}

/// `label` followed by `in <path>` when there is a `path` argument.
fn in_path_label(args: &serde_json::Value, label: String) -> String {
    match arg_text(args, "path") {
        Some(path) => format!("{label} in {path}"),
        None => label,
    }
}

fn read_file_label(args: &serde_json::Value) -> String {
    let line = |key: &str| args.get(key).and_then(serde_json::Value::as_u64);
    match (line("start_line"), line("end_line")) {
        (Some(start), Some(end)) => format!("{} L{start}-{end}", file_label(args, "Read")),
        (Some(start), None) => format!("{} from L{start}", file_label(args, "Read")),
        (None, Some(end)) => format!("{} L1-{end}", file_label(args, "Read")),
        (None, None) => file_label(args, "Read"),
    }
}

fn search_code_label(args: &serde_json::Value) -> String {
    let label = in_path_label(
        args,
        format!("Grepped {}", arg_text(args, "pattern").unwrap_or_default()),
    );
    match arg_text(args, "include") {
        Some(include) => format!("{label} ({include})"),
        None => label,
    }
}

fn task_label(args: &serde_json::Value) -> String {
    let agent = match arg_text(args, "subagent_type") {
        Some(kind) => format!("Delegated to @{kind}"),
        None => "Delegated".to_string(),
    };
    match arg_text(args, "prompt").and_then(|p| p.lines().map(str::trim).find(|l| !l.is_empty())) {
        Some(line) => format!("{agent}: {line}"),
        None => agent,
    }
}

fn other_tool_label(tool_name: &str, args: &serde_json::Value) -> String {
    let summary = format_tool_summary_from_value(tool_name, args);
    if summary.is_empty() {
        tool_name.to_string()
    } else {
        format!("{tool_name} {summary}")
    }
}

/// Tool arguments as JSON. Arguments that are still streaming give an
/// object of the top-level string fields that have fully arrived.
pub fn parse_tool_args(args_json: &str) -> serde_json::Value {
    ToolArgs::parse(args_json).value
}

/// Whether `args_json` is a whole JSON value rather than a streaming prefix.
pub fn is_complete_json(args_json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(args_json).is_ok()
}

/// The top-level string fields of a JSON object whose values have fully
/// arrived, from a buffer that may stop anywhere.
fn complete_string_fields(buf: &str) -> serde_json::Map<String, serde_json::Value> {
    let mut fields = serde_json::Map::new();
    let bytes = buf.as_bytes();
    let mut depth = 0usize;
    let mut key: Option<String> = None;
    let mut in_value = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let Some(end) = string_end(bytes, i) else {
                    break;
                };
                if depth == 1 {
                    let Ok(text) = serde_json::from_str::<String>(&buf[i..=end]) else {
                        break;
                    };
                    if in_value {
                        if let Some(key) = key.take() {
                            fields.insert(key, serde_json::Value::String(text));
                        }
                        in_value = false;
                    } else {
                        key = Some(text);
                    }
                }
                i = end;
            }
            b':' if depth == 1 => in_value = true,
            b',' if depth == 1 => {
                key = None;
                in_value = false;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }
    fields
}

/// Index of the quote closing the JSON string that opens at `start`.
fn string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// Last component of `path`.
pub fn file_name(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
}

/// Format a tool result for display.
///
/// `run_command` results arrive as the `{ ok, exit_code, stdout, stderr }`
/// envelope; they are shown as the command's output text. `task` results
/// are shown as the subagent's reply, after why it stopped if it didn't
/// complete. Anything else (or an envelope that fails to parse) is
/// returned unchanged.
pub fn format_tool_result(tool_name: &str, result: &str) -> String {
    match tool_name {
        "run_command" => format_command_result(result),
        "task" => format_task_result(result).unwrap_or_else(|| result.to_string()),
        _ => result.to_string(),
    }
}

/// A `SubagentResult`: why the subagent stopped unless it completed, its
/// reply, and the files it changed.
fn format_task_result(result: &str) -> Option<String> {
    let outcome = serde_json::from_str::<serde_json::Value>(result).ok()?;
    let reply = outcome.get("final_message")?.as_str()?.trim();
    let exit = outcome.get("exit")?;
    let reason = exit
        .get("reason")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let stopped = match exit.get("kind")?.as_str()? {
        "completed" => None,
        "cancelled" => Some("cancelled".to_string()),
        "timeout" => Some("timed out".to_string()),
        kind if reason.is_empty() => Some(kind.to_string()),
        kind => Some(format!("{kind}: {reason}")),
    };

    let mut parts: Vec<String> = stopped.into_iter().collect();
    if !reply.is_empty() {
        parts.push(reply.to_string());
    } else if parts.is_empty() {
        parts.push("(no reply)".to_string());
    }
    let files: Vec<&str> = outcome
        .get("files_changed")
        .and_then(serde_json::Value::as_array)
        .map(|files| files.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    if !files.is_empty() {
        parts.push(format!("files changed: {}", files.join(", ")));
    }
    Some(parts.join("\n\n"))
}

fn format_command_result(result: &str) -> String {
    let Ok(envelope) = serde_json::from_str::<serde_json::Value>(result) else {
        return format_background_start(result).unwrap_or_else(|| result.to_string());
    };
    let field = |key: &str| {
        envelope
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map_or("", str::trim_end)
    };
    let (stdout, stderr) = (field("stdout"), field("stderr"));
    let ok = envelope
        .get("ok")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);

    let mut parts = Vec::new();
    if !ok {
        if let Some(code) = envelope
            .get("exit_code")
            .and_then(serde_json::Value::as_i64)
        {
            parts.push(format!("exit {code}"));
        }
    }
    if !stdout.is_empty() {
        parts.push(stdout.to_string());
    }
    if !stderr.is_empty() {
        parts.push(format!("stderr:\n{stderr}"));
    }
    if stdout.is_empty() && stderr.is_empty() {
        parts.push("(no output)".to_string());
    }
    parts.join("\n")
}

/// What `run_command` says when it starts a command in the background,
/// as its pid, job id and log, without the command (shown with the call)
/// or the directions meant for the model.
fn format_background_start(result: &str) -> Option<String> {
    let rest = result.strip_prefix("Started in the background (pid ")?;
    let (pid, rest) = rest.split_once("): ")?;
    let (_, rest) = rest.rsplit_once("\nJob id: ")?;
    let (job, rest) = rest.split_once("\nOutput: ")?;
    let log = rest.lines().next()?;
    Some(format!(
        "Started in the background · pid {pid}\njob {job}\nlog {log}"
    ))
}

/// Format a tool summary given parsed JSON args.
fn format_tool_summary_from_value(tool_name: &str, args: &serde_json::Value) -> String {
    match tool_name {
        "run_command" => command_summary(args),
        _ => fields_summary(args),
    }
}

/// The `run_command` call's script, or its program and args.
fn command_summary(args: &serde_json::Value) -> String {
    if let Some(script) = ["shell_script", "command"]
        .iter()
        .find_map(|key| args.get(*key).and_then(|v| v.as_str()))
    {
        return script.to_string();
    }
    let program = args.get("program").and_then(|v| v.as_str()).unwrap_or("");
    let cmd_args = args
        .get("args")
        .and_then(|v| {
            v.as_array().map(|arr| {
                arr.iter()
                    .filter_map(|a| a.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
        })
        .unwrap_or_default();
    if cmd_args.is_empty() {
        program.to_string()
    } else {
        format!("{program} {cmd_args}")
    }
}

/// The first three fields as `key=value`, long strings cut short.
fn fields_summary(args: &serde_json::Value) -> String {
    let summary: Vec<String> = args
        .as_object()
        .map(|obj| {
            obj.iter()
                .take(3)
                .map(|(k, v)| format!("{k}={}", summary_value(v)))
                .collect()
        })
        .unwrap_or_default();
    summary.join(", ")
}

fn summary_value(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => {
            if s.chars().count() > 30 {
                format!("{}...", s.chars().take(27).collect::<String>())
            } else {
                s.clone()
            }
        }
        _ => v.to_string(),
    }
}

/// `950`, `12.4k`, `124k`, `1.2M`.
#[allow(clippy::cast_precision_loss)]
pub fn format_tokens(tokens: u64) -> String {
    match tokens {
        0..1_000 => tokens.to_string(),
        1_000..100_000 => format!("{:.1}k", tokens as f64 / 1_000.0),
        100_000..1_000_000 => format!("{}k", tokens / 1_000),
        _ => format!("{:.1}M", tokens as f64 / 1_000_000.0),
    }
}

/// `n` with thousands separators: `999`, `1,000`, `1,234,567`. Every
/// count the app shows a person goes through this.
pub fn format_count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A model's display label without the `Claude ` it starts with, in any
/// case: `Claude Opus 5.5` reads `Opus 5.5`. Other labels, and one that
/// is only `Claude`, are left as they are. For labels only: model ids and
/// API values keep the prefix.
pub fn short_model_label(label: &str) -> &str {
    const PREFIX: &str = "claude ";
    match label.split_at_checked(PREFIX.len()) {
        Some((head, rest)) if head.eq_ignore_ascii_case(PREFIX) && !rest.trim().is_empty() => rest,
        _ => label,
    }
}

/// `seconds` as a short duration: `45s`, `3m 05s`, `2h 10m`.
#[must_use]
pub fn format_duration(seconds: u64) -> String {
    match seconds {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m {:02}s", s / 60, s % 60),
        s => format!("{}h {:02}m", s / 3600, s % 3600 / 60),
    }
}

/// `<$0.01`, `$0.042`, `$3.50`.
pub fn format_cost(usd: f64) -> String {
    if usd < 0.01 {
        "<$0.01".to_string()
    } else if usd < 1.0 {
        format!("${usd:.3}")
    } else {
        format!("${usd:.2}")
    }
}

/// A list-price estimate, not a charge. Name any calls excluded from it,
/// even when there is no priced subtotal to show.
pub fn format_partial_cost(usd: Option<f64>, unpriced_calls: u32) -> Option<String> {
    let estimate = usd.map(|usd| format!("est. {}", format_cost(usd)));
    if unpriced_calls == 0 {
        return estimate;
    }
    let calls = if unpriced_calls == 1 { "call" } else { "calls" };
    let missing = format!("{unpriced_calls} {calls} missing rate or usage");
    Some(match estimate {
        Some(cost) => format!("{cost} ({missing})"),
        None => missing,
    })
}

#[cfg(test)]
mod tests;
