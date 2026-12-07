//! Heroku Platform API v3. A build is submitted to an app, not to a
//! separately addressable environment; confirm the immutable app ID and name.
use super::{spec, Api, IntegrationError, ToolEffect, ToolSpec, UNCERTAIN};
use serde_json::{json, Value};

pub(super) const ACCEPT: &str = "application/vnd.heroku+json; version=3";
const DEPLOY: &[&str] = &["target_id", "target_name", "source_url", "source_checksum"];
type Result<T> = std::result::Result<T, IntegrationError>;

pub(super) fn tools() -> Vec<ToolSpec> {
    vec![
        spec("list_targets", "List Heroku apps", &[], &["cursor"], ToolEffect::Read),
        spec("list_deployments", "List releases for a Heroku app", &["target_id"], &["cursor"], ToolEffect::Read),
        spec("deploy", "Submit an HTTPS source archive for build after confirming the app ID and name. source_checksum must be SHA256: followed by the archive's 64 hexadecimal digest characters.", DEPLOY, &[], ToolEffect::Write),
    ]
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

fn app_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn argument<'a>(api: &Api<'_>, args: &'a Value, key: &str) -> Result<&'a str> {
    text(args, key).ok_or_else(|| api.bad(&format!("Expected a non-empty {key}")))
}

async fn list(api: &Api<'_>, args: &Value, apps: bool) -> Result<Value> {
    let (path, default_range, key) = if apps {
        ("/apps".to_owned(), "id ..; max=20", "targets")
    } else {
        (
            format!("/apps/{}/releases", argument(api, args, "target_id")?),
            "version ..; order=desc,max=20",
            "deployments",
        )
    };
    let range = text(args, "cursor").unwrap_or(default_range);
    let (response, next) = api.request(&path, &[], None, Some(range)).await?;
    let invalid = || api.failure("Invalid Heroku list response");
    let mut items = Vec::new();
    for row in response.as_array().ok_or_else(invalid)? {
        let id = text(row, "id").ok_or_else(invalid)?;
        items.push(if apps {
            json!({"target_id": id, "target_name": text(row,"name").ok_or_else(invalid)?})
        } else {
            json!({"deployment_id": id, "status": text(row,"status").ok_or_else(invalid)?, "version": row["version"].as_u64().ok_or_else(invalid)?})
        });
    }
    Ok(json!({(key):items,"next_cursor":next}))
}

async fn deploy(api: &Api<'_>, args: &Value) -> Result<Value> {
    let source = argument(api, args, "source_url")?;
    let url = reqwest::Url::parse(source)
        .ok()
        .filter(|u| {
            source.starts_with("https://")
                && !source.contains('\\')
                && !source.chars().any(char::is_whitespace)
                && u.scheme() == "https"
                && u.host().is_some()
                && u.username().is_empty()
                && u.password().is_none()
                && u.fragment().is_none()
        })
        .ok_or_else(|| api.bad("Expected an HTTPS archive URL without userinfo or fragment"))?;
    let checksum = argument(api, args, "source_checksum")?;
    if !checksum
        .strip_prefix("SHA256:")
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(api.bad("Expected a SHA256 archive checksum"));
    }
    let id = argument(api, args, "target_id")?;
    let path = format!("/apps/{id}");
    let app = api.get(&path, &[]).await?;
    if text(&app, "id") != Some(id) || text(&app, "name") != text(args, "target_name") {
        return Err(api.bad("Heroku app ID or name did not match"));
    }
    let body = json!({"source_blob":{"url":url.as_str(),"checksum":checksum}});
    let build = api.post(&format!("{path}/builds"), &[], &body).await?;
    let invalid = || api.failure(UNCERTAIN);
    if build.get("app").is_some() && text(&build["app"], "id") != Some(id) {
        return Err(invalid());
    }
    Ok(
        json!({"build_id":text(&build,"id").ok_or_else(invalid)?,"status":text(&build,"status").ok_or_else(invalid)?}),
    )
}

pub(super) async fn call(api: &Api<'_>, tool: &str, args: &Value) -> Result<Value> {
    let (required, optional): (&[&str], &[&str]) = match tool {
        "list_targets" => (&[], &["cursor"]),
        "list_deployments" => (&["target_id"], &["cursor"]),
        "deploy" => (DEPLOY, &[]),
        _ => return Err(api.bad("Unknown Heroku tool")),
    };
    let fields = args
        .as_object()
        .ok_or_else(|| api.bad("Expected tool argument object"))?;
    if required.iter().any(|k| text(args, k).is_none())
        || fields.keys().any(|k| {
            (!required.contains(&k.as_str()) && !optional.contains(&k.as_str()))
                || text(args, k).is_none()
        })
        || text(args, "target_id").is_some_and(|id| !app_id(id))
    {
        return Err(api.bad("Missing or invalid Heroku tool arguments"));
    }
    match tool {
        "deploy" => deploy(api, args).await,
        _ => list(api, args, tool == "list_targets").await,
    }
}
