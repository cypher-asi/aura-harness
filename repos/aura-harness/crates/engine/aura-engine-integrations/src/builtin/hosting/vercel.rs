//! Team-scoped Vercel REST calls (contracts: https://openapi.vercel.sh/).
//! A redeploy requires matching project and source lookup results before the
//! only write. After a write, malformed responses are uncertain, not retryable.
use super::{Api, IntegrationError, UNCERTAIN};
use serde_json::{json, Value};

type Result<T> = std::result::Result<T, IntegrationError>;
const PROJECTS: &str = "/v10/projects";
const HISTORY: &str = "/v7/deployments";
const DEPLOY: &str = "/v13/deployments";
const LIMIT: usize = 20;

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

fn id<'a>(api: &Api<'_>, args: &'a Value, key: &str) -> Result<&'a str> {
    text(args, key)
        .filter(|v| {
            v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
        .ok_or_else(|| api.bad("Expected a Vercel ID"))
}

fn summary(v: &Value) -> Option<Value> {
    let revision = text(&v["gitSource"], "sha").or_else(|| {
        ["githubCommitSha", "gitlabCommitSha", "bitbucketCommitSha"]
            .iter()
            .find_map(|key| text(&v["meta"], key))
    });
    Some(json!({"deployment_id":text(v,"id")?,"status":text(v,"readyState")?,"revision":revision}))
}

async fn list(api: &Api<'_>, team: &str, args: &Value, projects: bool) -> Result<Value> {
    let mut query = vec![("teamId", team), ("limit", "20")];
    let project = if projects {
        None
    } else {
        Some(id(api, args, "target_id")?)
    };
    if let Some(project) = project {
        query.push(("projectId", project));
    }
    if let Some(cursor) = text(args, "cursor") {
        if !projects && cursor.parse::<u64>().is_err() {
            return Err(api.bad("Expected a deployment timestamp cursor"));
        }
        query.push((if projects { "from" } else { "until" }, cursor));
    }
    let res = api
        .get(if projects { PROJECTS } else { HISTORY }, &query)
        .await?;
    let invalid = || api.failure("Invalid Vercel list response");
    let rows = res[if projects { "projects" } else { "deployments" }]
        .as_array()
        .filter(|r| r.len() <= LIMIT)
        .ok_or_else(invalid)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let item = if projects && text(row, "accountId") == Some(team) {
            Some(
                json!({"target_id":text(row,"id").ok_or_else(invalid)?,"target_name":text(row,"name").ok_or_else(invalid)?}),
            )
        } else if !projects
            && text(row, "projectId") == project
            && text(row, "ownerId") == Some(team)
        {
            summary(row)
        } else {
            None
        };
        items.push(item.ok_or_else(invalid)?);
    }
    let next = match res["pagination"].get("next") {
        Some(Value::Null) => None,
        Some(Value::String(s)) if projects && !s.is_empty() => Some(s.clone()),
        Some(n) => Some(n.as_u64().ok_or_else(invalid)?.to_string()),
        None => return Err(invalid()),
    };
    Ok(json!({(if projects {"targets"} else {"deployments"}):items,"next_cursor":next}))
}

async fn deploy(api: &Api<'_>, team: &str, args: &Value) -> Result<Value> {
    let project = id(api, args, "target_id")?;
    let source = id(api, args, "deployment_id")?;
    let name = text(args, "target_name").ok_or_else(|| api.bad("Expected a project name"))?;
    let mut body = json!({"name":name,"project":project,"deploymentId":source});
    let environment = text(args, "environment");
    match environment {
        Some("preview") => (),
        Some("production") => body["target"] = json!("production"),
        _ => return Err(api.bad("Expected preview or production environment")),
    }
    let scope = [("teamId", team)];
    let target = api.get(&format!("/v9/projects/{project}"), &scope).await?;
    if text(&target, "id") != Some(project)
        || text(&target, "name") != Some(name)
        || text(&target, "accountId") != Some(team)
    {
        return Err(api.bad("Vercel project ID, name or account did not match"));
    }
    let deployment = api.get(&format!("{DEPLOY}/{source}"), &scope).await?;
    if text(&deployment, "id") != Some(source) || text(&deployment, "projectId") != Some(project) {
        return Err(api.bad("Vercel source deployment ID or project did not match"));
    }
    // Preview omits target on the wire, so a redeploy could inherit the source target.
    // Vercel represents a preview target as JSON null; a missing field is not evidence.
    if environment == Some("preview")
        && (!(deployment.get("target") == Some(&Value::Null)
            || text(&deployment, "target") == Some("preview"))
            || !deployment["customEnvironmentId"].is_null()
            || !deployment["customEnvironment"].is_null())
    {
        return Err(api.bad("Preview redeploy requires a verified preview source"));
    }
    let res = api
        .post(DEPLOY, &[("teamId", team), ("forceNew", "1")], &body)
        .await?;
    summary(&res).ok_or_else(|| api.failure(UNCERTAIN))
}

pub(super) async fn call(api: &Api<'_>, tool: &str, args: &Value) -> Result<Value> {
    let (required, optional): (&[&str], &[&str]) = match tool {
        "list_targets" => (&[], &["cursor"]),
        "list_deployments" => (&["target_id"], &["cursor"]),
        "deploy" => (
            &["target_id", "target_name", "deployment_id", "environment"],
            &[],
        ),
        _ => return Err(api.bad("Unknown Vercel tool")),
    };
    let fields = args
        .as_object()
        .ok_or_else(|| api.bad("Expected tool argument object"))?;
    if required.iter().any(|key| text(args, key).is_none())
        || fields.keys().any(|key| {
            (!required.contains(&key.as_str()) && !optional.contains(&key.as_str()))
                || text(args, key).is_none()
        })
    {
        return Err(api.bad("Missing or invalid Vercel tool arguments"));
    }
    let team = api
        .team_id()
        .ok_or_else(|| api.failure("Vercel team is required"))?;
    match tool {
        "deploy" => deploy(api, team, args).await,
        _ => list(api, team, args, tool == "list_targets").await,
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
        let reply = format!(
            "HTTP/1.1 {status} Mock\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
            json.len()
        );
        reader.get_mut().write_all(reply.as_bytes()).await.unwrap();
    }
    async fn invoke(tool: &str, args: Value, script: Vec<Exchange>) -> Result<Value> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let provider = Hosting::vercel();
        let ctx = IntegrationContext::new(
            provider.manifest().id.clone(),
            reqwest::Client::new(),
            Duration::from_secs(3),
        )
        .with_config(BTreeMap::from([
            ("test_origin".into(), origin),
            ("team_id".into(), "team_a".into()),
        ]))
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
    const PROJECT: &str = "GET /v9/projects/prj_a?teamId=team_a";
    const SOURCE: &str = "GET /v13/deployments/dpl_a?teamId=team_a";
    const POST: &str = "POST /v13/deployments?teamId=team_a&forceNew=1";
    fn project() -> Value {
        json!({"id":"prj_a","name":"app","accountId":"team_a"})
    }
    fn source() -> Value {
        json!({"id":"dpl_a","projectId":"prj_a","target":null})
    }
    fn args(env: &str) -> Value {
        json!({"target_id":"prj_a","target_name":"app","deployment_id":"dpl_a","environment":env})
    }
    fn checked() -> Vec<Exchange> {
        vec![
            Exchange(PROJECT, None, 200, project()),
            Exchange(SOURCE, None, 200, source()),
        ]
    }
    fn preview_body() -> Value {
        json!({"project":"prj_a","name":"app","deploymentId":"dpl_a"})
    }
    #[tokio::test]
    async fn paginated_project_and_deployment_discovery() {
        let page = invoke(
            "list_targets",
            json!({"cursor":"NEXT"}),
            vec![Exchange(
                "GET /v10/projects?teamId=team_a&limit=20&from=NEXT",
                None,
                200,
                json!({"projects":[project()],"pagination":{"next":"TOKEN"}}),
            )],
        )
        .await
        .unwrap();
        assert_eq!(
            page,
            json!({"targets":[{"target_id":"prj_a","target_name":"app"}],"next_cursor":"TOKEN"})
        );
        let page = invoke("list_deployments",json!({"target_id":"prj_a","cursor":"1234"}),vec![Exchange("GET /v7/deployments?teamId=team_a&limit=20&projectId=prj_a&until=1234",None,200,json!({"deployments":[{"id":"dpl_a","ownerId":"team_a","projectId":"prj_a","readyState":"READY","meta":{"githubCommitSha":"abc","private":"hidden"}}],"pagination":{"next":123}}))]).await.unwrap();
        assert_eq!(
            page,
            json!({"deployments":[{"deployment_id":"dpl_a","status":"READY","revision":"abc"}],"next_cursor":"123"})
        );
    }
    #[tokio::test]
    async fn checked_redeploy_encodes_each_environment() {
        for env in ["production", "preview"] {
            let mut script = checked();
            let mut body = preview_body();
            if env == "production" {
                body["target"] = json!("production");
            }
            script.push(Exchange(POST,Some(body),201,json!({"id":"dpl_b","readyState":"QUEUED","gitSource":{"sha":"abc"},"env":["hidden"]})));
            assert_eq!(
                invoke("deploy", args(env), script).await.unwrap(),
                json!({"deployment_id":"dpl_b","revision":"abc","status":"QUEUED"})
            );
        }
    }
    #[tokio::test]
    async fn preview_rejects_non_preview_or_ambiguous_source_before_post() {
        for fields in [
            json!({"target":"production"}),
            json!({}),
            json!({"target":"staging"}),
            json!({"target":false}),
            json!({"target":null,"customEnvironmentId":"env_staging"}),
            json!({"target":null,"customEnvironment":{"slug":"staging"}}),
        ] {
            let mut row = json!({"id":"dpl_a","projectId":"prj_a"});
            row.as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            let script = vec![
                Exchange(PROJECT, None, 200, project()),
                Exchange(SOURCE, None, 200, row),
            ];
            assert!(matches!(
                invoke("deploy", args("preview"), script).await,
                Err(IntegrationError::BadArgs { .. })
            ));
        }
    }
    #[tokio::test]
    async fn rejects_missing_or_unsupported_arguments_before_lookup() {
        for key in ["environment", "target_id", "target_name", "deployment_id"] {
            let mut input = args("preview");
            input.as_object_mut().unwrap().remove(key);
            assert!(matches!(
                invoke("deploy", input, vec![]).await,
                Err(IntegrationError::BadArgs { .. })
            ));
        }
        for (key, val) in [
            ("environment", "staging"),
            ("deployment_id", "../other"),
            ("target_id", "x%2Fy"),
            ("team_id", "override"),
        ] {
            let mut input = args("preview");
            input[key] = json!(val);
            assert!(matches!(
                invoke("deploy", input, vec![]).await,
                Err(IntegrationError::BadArgs { .. })
            ));
        }
    }
    #[tokio::test]
    async fn rejects_project_or_source_mismatch_before_post() {
        for key in ["id", "name", "accountId"] {
            let mut row = project();
            row[key] = json!("other");
            assert!(matches!(
                invoke(
                    "deploy",
                    args("production"),
                    vec![Exchange(PROJECT, None, 200, row)]
                )
                .await,
                Err(IntegrationError::BadArgs { .. })
            ));
        }
        for key in ["id", "projectId"] {
            let mut row = source();
            row[key] = json!("other");
            assert!(matches!(
                invoke(
                    "deploy",
                    args("preview"),
                    vec![
                        Exchange(PROJECT, None, 200, project()),
                        Exchange(SOURCE, None, 200, row)
                    ]
                )
                .await,
                Err(IntegrationError::BadArgs { .. })
            ));
        }
    }
    #[tokio::test]
    async fn failed_or_malformed_post_is_sanitized_and_uncertain() {
        for status in [201, 503] {
            let mut script = checked();
            script.push(Exchange(
                POST,
                Some(preview_body()),
                status,
                json!({"message":"sensitive-detail"}),
            ));
            let err = invoke("deploy", args("preview"), script)
                .await
                .unwrap_err()
                .to_string();
            assert!(err.contains(UNCERTAIN));
            assert!(!err.contains("sensitive-detail"));
        }
    }
}
