//! Render v1 uses cursor-wrapped list entries but bare objects for service
//! lookup and deploy creation. Only project known fields out of either shape.
use super::{Api, IntegrationError, UNCERTAIN};
use serde_json::{json, Value};

const SERVICES: &str = "/v1/services";
const PAGE_SIZE: usize = 20;

type Result<T> = std::result::Result<T, IntegrationError>;

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

fn service_path(api: &Api<'_>, args: &Value) -> Result<String> {
    let id = text(args, "target_id")
        .filter(|id| {
            id.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .ok_or_else(|| api.bad("Expected a Render service ID"))?;
    Ok(format!("{SERVICES}/{id}"))
}

fn target(v: &Value) -> Option<Value> {
    Some(
        json!({"target_id":text(v,"id")?, "target_name":text(v,"name")?, "environment":text(v,"environmentId")}),
    )
}

fn deployment(v: &Value) -> Option<Value> {
    Some(
        json!({"deployment_id":text(v,"id")?, "status":text(v,"status")?, "revision":text(&v["commit"],"id")}),
    )
}

async fn list(api: &Api<'_>, args: &Value, services: bool) -> Result<Value> {
    let path = if services {
        SERVICES.to_owned()
    } else {
        format!("{}/deploys", service_path(api, args)?)
    };
    let limit = PAGE_SIZE.to_string();
    let mut query = vec![("limit", limit.as_str())];
    if let Some(cursor) = text(args, "cursor") {
        query.push(("cursor", cursor));
    }
    let response = api.get(&path, &query).await?;
    let invalid = || api.failure("Invalid Render list response");
    let rows = response
        .as_array()
        .filter(|r| r.len() <= PAGE_SIZE)
        .ok_or_else(invalid)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let item = if services {
            target(&row["service"])
        } else {
            deployment(&row["deploy"])
        };
        items.push(item.ok_or_else(invalid)?);
    }
    let cursor = rows
        .last()
        .map(|row| text(row, "cursor").ok_or_else(invalid))
        .transpose()?;
    let key = if services { "targets" } else { "deployments" };
    Ok(json!({(key):items,"next_cursor":cursor}))
}

// commitId is unsupported for cron jobs and cannot pin an image. Fail
// closed for unknown service types/runtimes rather than deploy latest.
fn supports_commit(service: &Value) -> bool {
    if text(service, "repo").is_none() || text(service, "imagePath").is_some() {
        return false;
    }
    let details = &service["serviceDetails"];
    let runtimes = [details.get("runtime"), details.get("env")];
    if !runtimes.iter().flatten().all(|v| {
        matches!(
            v.as_str(),
            Some("docker" | "elixir" | "go" | "node" | "python" | "ruby" | "rust")
        )
    }) {
        return false;
    }
    match text(service, "type") {
        Some("static_site") => true, // static sites have no runtime field
        Some("web_service" | "private_service" | "background_worker") => {
            runtimes.iter().any(Option::is_some)
        }
        _ => false,
    }
}

async fn deploy(api: &Api<'_>, args: &Value) -> Result<Value> {
    let path = service_path(api, args)?;
    let sha = text(args, "revision")
        .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| api.bad("Expected a full 40-digit hexadecimal Git commit SHA"))?;
    let service = api.get(&path, &[]).await?;
    for (actual, requested) in [
        ("id", "target_id"),
        ("name", "target_name"),
        ("environmentId", "environment"),
    ] {
        if text(&service, actual) != text(args, requested) {
            return Err(api.bad("Render service ID, name or environment did not match"));
        }
    }
    if !supports_commit(&service) {
        return Err(api.bad("Render service does not support a Git revision deploy"));
    }
    let response = api
        .post(&format!("{path}/deploys"), &[], &json!({"commitId":sha}))
        .await?;
    if text(&response["commit"], "id").is_some_and(|actual| !actual.eq_ignore_ascii_case(sha)) {
        return Err(api.failure(UNCERTAIN));
    }
    deployment(&response).ok_or_else(|| api.failure(UNCERTAIN))
}

pub(super) async fn call(api: &Api<'_>, tool: &str, args: &Value) -> Result<Value> {
    let (required, optional): (&[&str], &[&str]) = match tool {
        "list_targets" => (&[], &["cursor"]),
        "list_deployments" => (&["target_id"], &["cursor"]),
        "deploy" => (
            &["target_id", "target_name", "environment", "revision"],
            &[],
        ),
        _ => return Err(api.bad("Unknown Render tool")),
    };
    let fields = args
        .as_object()
        .ok_or_else(|| api.bad("Expected tool argument object"))?;
    if required.iter().any(|k| text(args, k).is_none())
        || fields.keys().any(|k| {
            (!required.contains(&k.as_str()) && !optional.contains(&k.as_str()))
                || text(args, k).is_none()
        })
    {
        return Err(api.bad("Missing or invalid Render tool arguments"));
    }
    match tool {
        "deploy" => deploy(api, args).await,
        _ => list(api, args, tool == "list_targets").await,
    }
}

#[cfg(test)]
mod tests {
    use super::super::Hosting;
    use super::*;
    use crate::{Integration, IntegrationContext, Secret, SecretSource};
    use std::{collections::BTreeMap, time::Duration};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::{TcpListener, TcpStream};

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
    const LOOKUP: &str = "GET /v1/services/srv-app";
    const POST: &str = "POST /v1/services/srv-app/deploys";
    fn args() -> Value {
        json!({"target_id":"srv-app","target_name":"app","environment":"evm-prod","revision":SHA})
    }
    fn service() -> Value {
        json!({"id":"srv-app","name":"app","environmentId":"evm-prod","type":"web_service","repo":"https://example.invalid/repo","serviceDetails":{"runtime":"docker"},"private":"hidden"})
    }
    fn created() -> Value {
        json!({"id":"dep-one","status":"created","commit":{"id":SHA,"message":"hidden"}})
    }
    fn summary() -> Value {
        json!({"deployment_id":"dep-one","status":"created","revision":SHA})
    }

    struct Exchange(&'static str, Option<Value>, u16, Value);
    async fn respond(stream: TcpStream, Exchange(line, body, status, response): Exchange) {
        let mut reader = BufReader::new(stream);
        let mut header = String::new();
        reader.read_line(&mut header).await.unwrap();
        assert_eq!(header.trim_end(), format!("{line} HTTP/1.1"));
        let mut auth = false;
        let mut length = 0;
        loop {
            header.clear();
            assert_ne!(reader.read_line(&mut header).await.unwrap(), 0);
            if header == "\r\n" {
                break;
            }
            let (name, val) = header.trim_end().split_once(':').unwrap();
            if name.eq_ignore_ascii_case("authorization") {
                auth = val.trim() == "Bearer test-token";
            }
            if name.eq_ignore_ascii_case("content-length") {
                length = val.trim().parse().unwrap();
            }
        }
        assert!(auth);
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes).await.unwrap();
        assert_eq!(
            (length > 0).then(|| serde_json::from_slice::<Value>(&bytes).unwrap()),
            body
        );
        let json = response.to_string();
        let reply=format!("HTTP/1.1 {status} Mock\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",json.len());
        reader.get_mut().write_all(reply.as_bytes()).await.unwrap();
    }
    async fn invoke(tool: &str, args: Value, script: Vec<Exchange>) -> Result<Value> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let provider = Hosting::render();
        let ctx = IntegrationContext::new(
            provider.manifest().id.clone(),
            reqwest::Client::new(),
            Duration::from_secs(3),
        )
        .with_config(BTreeMap::from([("test_origin".into(), origin)]))
        .with_secret(Secret::new("test-token"), SecretSource::Stored);
        let server = async move {
            for exchange in script {
                respond(listener.accept().await.unwrap().0, exchange).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(provider.call_tool(&ctx, tool, args), server).0
        })
        .await
        .unwrap()
    }
    #[tokio::test]
    async fn discovery_and_history_project_cursor_envelopes() {
        let targets = invoke(
            "list_targets",
            json!({"cursor":"a+b"}),
            vec![Exchange(
                "GET /v1/services?limit=20&cursor=a%2Bb",
                None,
                200,
                json!([{"cursor":"next","service":service()}]),
            )],
        )
        .await
        .unwrap();
        assert_eq!(
            targets,
            json!({"targets":[{"target_id":"srv-app","target_name":"app","environment":"evm-prod"}],"next_cursor":"next"})
        );
        let history = invoke(
            "list_deployments",
            json!({"target_id":"srv-app","cursor":"next"}),
            vec![Exchange(
                "GET /v1/services/srv-app/deploys?limit=20&cursor=next",
                None,
                200,
                json!([{"cursor":"end","deploy":created()}]),
            )],
        )
        .await
        .unwrap();
        assert_eq!(
            history,
            json!({"deployments":[summary()],"next_cursor":"end"})
        );
    }
    #[tokio::test]
    async fn deploy_checks_service_then_posts_only_commit_id() {
        let deployed = invoke(
            "deploy",
            args(),
            vec![
                Exchange(LOOKUP, None, 200, service()),
                Exchange(POST, Some(json!({"commitId":SHA})), 201, created()),
            ],
        )
        .await
        .unwrap();
        assert_eq!(deployed, summary());
    }
    #[tokio::test]
    async fn invalid_arguments_fail_before_lookup() {
        for (key, value) in [
            ("revision", json!("main")),
            ("revision", json!("z".repeat(40))),
            ("revision", Value::Null),
            ("environment", json!(" ")),
            ("target_id", json!("../services")),
            ("commitId", json!(SHA)),
        ] {
            let mut input = args();
            input[key] = value;
            assert!(matches!(
                invoke("deploy", input, vec![]).await,
                Err(IntegrationError::BadArgs { .. })
            ));
        }
    }
    #[tokio::test]
    async fn mismatches_missing_environment_and_unpinnable_services_fail_before_post() {
        for (pointer, value) in [
            ("/id", json!("srv-other")),
            ("/name", json!("other")),
            ("/environmentId", json!("evm-other")),
            ("/environmentId", Value::Null),
            ("/serviceDetails", json!({"runtime":"image"})),
            ("/serviceDetails", json!({"env":"image","runtime":"docker"})),
            ("/serviceDetails", json!({})),
            ("/serviceDetails/runtime", json!("unrecognized")),
            ("/repo", Value::Null),
            ("/type", json!("cron_job")),
        ] {
            let mut actual = service();
            *actual.pointer_mut(pointer).unwrap() = value;
            assert!(matches!(
                invoke("deploy", args(), vec![Exchange(LOOKUP, None, 200, actual)]).await,
                Err(IntegrationError::BadArgs { .. })
            ));
        }
    }
    #[tokio::test]
    async fn failed_post_is_uncertain_and_does_not_leak_body() {
        let err = invoke(
            "deploy",
            args(),
            vec![
                Exchange(LOOKUP, None, 200, service()),
                Exchange(
                    POST,
                    Some(json!({"commitId":SHA})),
                    503,
                    json!({"private":"sensitive-detail"}),
                ),
            ],
        )
        .await
        .unwrap_err()
        .to_string();
        assert!(err.contains(UNCERTAIN));
        assert!(!err.contains("sensitive-detail"));
    }
}
