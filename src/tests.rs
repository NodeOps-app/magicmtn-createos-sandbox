use super::*;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

const SESSION: &str = "7ef9f796-2119-411d-a156-9213d6ccf6f7";
fn image() -> String {
    format!("registry.example.com/linux@sha256:{}", "a".repeat(64))
}
fn spec() -> String {
    format!("image:{}|{SESSION}", image())
}
fn provider(url: &str) -> Provider {
    Provider {
        client: Client::builder()
            .api_key("test-only")
            .base_url(url)
            .retry(RetryOptions {
                max_retries: 0,
                ..Default::default()
            })
            .build()
            .unwrap(),
        owner: Some("account".into()),
        images: [(image(), "tpl-demo".into())].into(),
        provision: Default::default(),
    }
}
fn sandbox() -> Value {
    json!({"id":"sb-demo","status":"running","shape":SHAPE,"vcpu":2,"mem_mib":2048,"disk_mib":10240,
 "expires_at":"2030-01-01T00:00:00Z","ip":"10.1.0.2","spawn_ms":10.0,"bandwidth_quota_bytes":0,
 "labels":{"magicmtn_provider":"createos","magicmtn_session":SESSION},"rootfs":"tpl-demo"})
}
fn identity() -> Value {
    json!({"user_id":"account","stats":{"running":0,"paused":0,"other":0,"total":0}})
}
fn output() -> Value {
    json!({"result":{"stdout":json!({"stdout":"/computer\n","stderr":"","timed_out":false,"truncated":false,"elapsed_ms":5,"exit_code":0}).to_string(),"stderr":"","exit_code":0},"exec_ms":10.0})
}
type Step = (&'static str, u16, Value);
fn mock(steps: Vec<Step>) -> (Provider, thread::JoinHandle<()>) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let p = provider(&format!("http://{}", socket.local_addr().unwrap()));
    let handle = thread::spawn(move || {
        for (prefix, status, data) in steps {
            let (mut conn, _) = socket.accept().unwrap();
            let mut reader = BufReader::new(&conn);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with(prefix), "{line} expected {prefix}");
            let mut size = 0;
            let mut auth = false;
            loop {
                line.clear();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                let header = line.to_lowercase();
                if let Some(v) = header.strip_prefix("content-length:") {
                    size = v.trim().parse().unwrap()
                }
                auth |= header.trim() == "x-api-key: test-only";
            }
            assert!(auth);
            let mut buf = vec![0; size];
            reader.read_exact(&mut buf).unwrap();
            if size > 0 {
                let body: Value = serde_json::from_slice(&buf).unwrap();
                assert!(!body.to_string().contains("test-only"));
                if prefix == "POST /v1/sandboxes " {
                    assert_eq!(body["timeout_minutes"], 5);
                    assert_eq!(body["labels"]["magicmtn_session"], SESSION);
                    if status == 200 {
                        assert_eq!(body["rootfs"], data["rootfs"]);
                    }
                    assert_ne!(body["ingress"], true);
                } else if body["cmd"] == "/bin/sh" {
                    assert_eq!(body["args"][1], include_str!("bootstrap.sh"));
                } else {
                    assert_eq!(body["cmd"], "/usr/bin/python3")
                }
            }
            let response = json!({"status":"success","data":data}).to_string();
            write!(conn,"HTTP/1.1 {status} response\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
        }
    });
    (p, handle)
}
const GET: &str = "GET /v1/sandboxes/sb";
const EXEC: &str = "POST /v1/sandboxes/sb";
const DELETE: &str = "DELETE /v1/sandboxes/sb";
const WHO: &str = "GET /v1/whoami";
const LIST: &str = "GET /v1/sandboxes?";
fn launch_steps() -> Vec<Step> {
    vec![
        (WHO, 200, identity()),
        (LIST, 200, json!([])),
        ("POST /v1/sandboxes ", 200, sandbox()),
        (GET, 200, sandbox()),
        (GET, 200, sandbox()),
    ]
}
#[tokio::test]
async fn lifecycle() {
    let mut steps = launch_steps();
    let mut foreign = sandbox();
    foreign["labels"]["magicmtn_session"] = json!("foreign");
    steps.extend([
        (EXEC, 200, output()),
        (GET, 200, sandbox()),
        (GET, 200, sandbox()),
        (EXEC, 200, output()),
        (GET, 200, foreign),
        (GET, 200, sandbox()),
        (DELETE, 200, json!({"status":"destroyed"})),
        (GET, 404, json!({})),
        (GET, 404, json!({})),
    ]);
    let (p, handle) = mock(steps);
    let vm = p
        .create(&spec(), &EgressPolicy::Unrestricted)
        .await
        .unwrap();
    assert_eq!(p.status(&vm).await.unwrap(), SandboxState::Running);
    assert_eq!(p.exec(&vm, "pwd", &[]).await.unwrap(), "/computer\n");
    assert!(p.terminate(&vm).await.is_err());
    p.terminate(&vm).await.unwrap();
    p.terminate(&vm).await.unwrap();
    assert_eq!(p.status(&vm).await.unwrap(), SandboxState::Missing);
    handle.join().unwrap()
}
#[tokio::test]
async fn cleanup_on_probe_failure() {
    let mut steps = launch_steps();
    steps.extend([
        (EXEC, 500, json!({})),
        (DELETE, 200, json!({"status":"destroyed"})),
    ]);
    let (p, h) = mock(steps);
    assert!(
        p.create(&spec(), &EgressPolicy::Unrestricted)
            .await
            .is_err()
    );
    h.join().unwrap();
}
#[tokio::test]
async fn setup_and_duplicate_session() {
    let (p, h) = mock(vec![
        (WHO, 200, identity()),
        (WHO, 401, json!("sensitive")),
        (WHO, 200, identity()),
        (LIST, 200, json!([sandbox()])),
    ]);
    let c = p
        .configure(
            &[(
                "templates".into(),
                serde_json::to_string(&p.images).unwrap(),
            )]
            .into(),
        )
        .await
        .unwrap();
    assert_eq!(c.account, "account");
    assert_eq!(c.configuration.len(), 2);
    assert_eq!(
        p.verify().await.unwrap_err().to_string(),
        "CreateOS HTTP 401"
    );
    assert!(
        p.create(&spec(), &EgressPolicy::Unrestricted)
            .await
            .unwrap_err()
            .to_string()
            .contains("already exists")
    );
    h.join().unwrap();
}
#[tokio::test]
async fn local_validation() {
    let p = provider("http://127.0.0.1:1");
    assert!(templates(r#"{"linux:latest":"tpl"}"#).is_err());
    for ttl in [0, 60, 121, 86460] {
        assert!(
            p.launch(&spec(), ttl, &EgressPolicy::Unrestricted)
                .await
                .unwrap_err()
                .to_string()
                .contains("minutes")
        )
    }
    assert!(
        p.launch(&spec(), 300, &EgressPolicy::Restricted(Default::default()))
            .await
            .unwrap_err()
            .to_string()
            .contains("unrestricted")
    );
}

#[tokio::test]
async fn failed_create_is_not_replayed() {
    let mut steps = launch_steps();
    steps.truncate(2);
    steps.push(("POST /v1/sandboxes ", 503, json!("secret")));
    let (p, h) = mock(steps);
    let err = p
        .create(&spec(), &EgressPolicy::Unrestricted)
        .await
        .unwrap_err();
    assert!(err.to_string().contains(SESSION));
    assert!(!format!("{err:#}").contains("secret"));
    h.join().unwrap();
}

#[tokio::test]
async fn mismatched_account_blocks_creation() {
    let mut other = identity();
    other["user_id"] = json!("another");
    let (p, h) = mock(vec![(WHO, 200, other)]);
    let err = p
        .create(&spec(), &EgressPolicy::Unrestricted)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("account mismatch"));
    h.join().unwrap();
}

#[tokio::test]
async fn default_devbox_installs_before_probe_and_cleans_up_errors() {
    for success in [true, false] {
        let mut steps = launch_steps();
        for (_, _, data) in &mut steps[2..] {
            data["rootfs"] = json!(DEVBOX);
        }
        steps.insert(0, (WHO, 200, identity()));
        let marker = if success {
            "magicmtn-ready\n"
        } else {
            "partial install"
        };
        steps.push((
            EXEC,
            200,
            json!({"result":{"stdout":marker,"stderr":"","exit_code":0},"exec_ms":100}),
        ));
        if success {
            steps.push((EXEC, 200, output()));
        } else {
            steps.push((DELETE, 200, json!({"status":"destroyed"})));
        }
        let (mut p, h) = mock(steps);
        let config = p.configure(&Settings::new()).await.unwrap();
        p.images = templates(&config.configuration[MAP]).unwrap();
        assert!(
            p.create(&spec(), &EgressPolicy::Unrestricted)
                .await
                .is_err()
        );
        let result = p
            .create(
                &format!("image:{CANONICAL}|{SESSION}"),
                &EgressPolicy::Unrestricted,
            )
            .await;
        if success {
            assert_eq!(result.unwrap().metadata.unwrap()["rootfs"], DEVBOX);
        } else {
            assert!(result.unwrap_err().to_string().contains("installation"));
        }
        h.join().unwrap();
    }
}
