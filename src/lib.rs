use anyhow::{Context, Result, anyhow, bail, ensure};
use createos::{
    Client, CreateSandboxRequest, Instance, ListSandboxesOptions, RetryOptions, RunCommandRequest,
    WaitOptions,
};
use magicmtn_sdk::{
    BoxFuture, ExecResult, ProviderSandbox, SandboxBackend, SandboxState, ScpDirection,
    computer::{ComputerAllocation, ComputerOffering, EgressPolicy, OperatingSystem},
    plugin::{Capabilities, CredentialValues, SandboxOperation},
    provider_setup::{ConfiguredConnection, ProviderSetup},
};
use serde_json::json;
use std::{collections::BTreeMap, path::Path, time::Duration};
use uuid::Uuid;

const SHAPE: &str = "s-2vcpu-2gb";
const DEVBOX: &str = "devbox:1";
// Upstream core/data/canonical-image.json at the revision in bootstrap.sh.
const CANONICAL: &str = "ghcr.io/usemagicmtn/canonical@sha256:b4aab47271dfb8fe2187aea01989da1183e463b825b846231b40b5983db54f4d";
const MAP: &str = "MAGICMTN_CREATEOS_TEMPLATES";
const OWNER: &str = "MAGICMTN_CREATEOS_USER_ID";
type Settings = BTreeMap<String, String>;

fn offering() -> ComputerOffering {
    ComputerOffering {
        id: SHAPE.into(),
        os: OperatingSystem::Linux,
        vcpu: 2,
        ram_mib: 2048,
        min_disk_gib: 10,
        max_disk_gib: 10,
    }
}
pub fn capabilities() -> Capabilities {
    use SandboxOperation::*;
    let mut c =
        Capabilities::sandbox(vec![Create, Status, Terminate, Exec, ExecBounded]).with_egress();
    c.computer_offerings = vec![offering()];
    c
}
fn valid_image(s: &str) -> bool {
    s.len() <= 512
        && s.split_once("@sha256:").is_some_and(|(name, d)| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._/:".contains(&b))
                && d.len() == 64
                && d.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
}
fn templates(raw: &str) -> Result<Settings> {
    let map: Settings = serde_json::from_str(raw).context("expected templates JSON object")?;
    ensure!(
        !map.is_empty()
            && map.iter().all(|(k, v)| valid_image(k)
                && (v != DEVBOX || k == CANONICAL)
                && !v.is_empty()
                && v.len() <= 256
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))),
        "invalid pinned image or rootfs ID"
    );
    Ok(map)
}
fn api(e: createos::Error) -> anyhow::Error {
    match e {
        createos::Error::Api(a) => anyhow!("CreateOS HTTP {}", a.status.as_u16()),
        _ => anyhow!("CreateOS request failed or returned an invalid response"),
    }
}
fn missing(e: &createos::Error) -> bool {
    matches!(e,createos::Error::Api(a) if a.status.as_u16()==404)
}
pub struct Provider {
    client: Client,
    images: Settings,
    owner: Option<String>,
    provision: tokio::sync::Mutex<()>,
}
impl Provider {
    pub fn new(keys: CredentialValues) -> Result<Self> {
        let key = keys
            .0
            .get("CREATEOS_API_KEY")
            .filter(|s| !s.trim().is_empty())
            .context("missing CreateOS credential")?;
        let client = Client::builder()
            .api_key(key)
            .base_url("https://api.sb.createos.sh")
            .timeout(Duration::from_secs(40))
            .retry(RetryOptions {
                max_retries: 0,
                ..Default::default()
            })
            .build()
            .map_err(api)?;
        Ok(Self {
            client,
            images: std::env::var(MAP)
                .ok()
                .map(|s| templates(&s))
                .transpose()?
                .unwrap_or_default(),
            owner: std::env::var(OWNER).ok(),
            provision: Default::default(),
        })
    }
    async fn identity(&self) -> Result<String> {
        let id = self.client.who_am_i().await.map_err(api)?.user_id;
        ensure!(
            !id.is_empty() && self.owner.as_ref().is_none_or(|v| v == &id),
            "CreateOS account mismatch"
        );
        Ok(id)
    }
    async fn lookup(&self, s: &ProviderSandbox) -> Result<Option<Instance>> {
        let id = &s.provider_id;
        ensure!(
            id.starts_with("sb-")
                && id.len() <= 128
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
            "invalid sandbox ID"
        );
        let m = s.metadata.as_ref().context("missing metadata")?;
        let session = m["session"].as_str().context("missing session")?;
        ensure!(
            m["provider"] == "createos"
                && Uuid::parse_str(session).is_ok()
                && m["owner"] == self.owner.as_deref().context("missing connection")?,
            "invalid sandbox identity"
        );
        let vm = match self.client.sandbox(id).await {
            Ok(v) => v,
            Err(e) if missing(&e) => return Ok(None),
            Err(e) => return Err(api(e)),
        };
        let d = vm.data();
        ensure!(
            d.id == *id
                && d.labels
                    .get("magicmtn_session")
                    .is_some_and(|v| v == session)
                && d.labels
                    .get("magicmtn_provider")
                    .is_some_and(|v| v == "createos"),
            "sandbox ownership mismatch"
        );
        Ok(Some(vm))
    }
    async fn launch(&self, spec: &str, ttl: u32, policy: &EgressPolicy) -> Result<ProviderSandbox> {
        ensure!(
            matches!(policy, EgressPolicy::Unrestricted),
            "CreateOS requires explicit unrestricted egress"
        );
        ensure!(
            (120..=86400).contains(&ttl) && ttl.is_multiple_of(60),
            "expected 2–1440 whole minutes"
        );
        let (image, session) = spec
            .strip_prefix("image:")
            .and_then(|s| s.rsplit_once('|'))
            .context("expected image and session")?;
        let uuid = Uuid::parse_str(session)?;
        ensure!(!uuid.is_nil(), "nil session");
        let root = self.images.get(image).context("unconfigured image")?;
        let owner = self.owner.as_deref().context("missing connection")?;
        let labels = std::collections::HashMap::from([
            ("magicmtn_session".into(), uuid.to_string()),
            ("magicmtn_provider".into(), "createos".into()),
        ]);
        let _guard = self.provision.lock().await;
        self.identity().await?;
        let existing = self
            .client
            .sandboxes(ListSandboxesOptions {
                labels: labels.clone(),
                limit: Some(1),
                ..Default::default()
            })
            .await
            .map_err(api)?;
        ensure!(
            existing.is_empty(),
            "session already exists, reconcile before retrying"
        );
        let vm = self
            .client
            .create_sandbox(CreateSandboxRequest {
                shape: SHAPE.into(),
                disk_mib: Some(10240),
                rootfs: Some(root.clone()),
                labels,
                name: Some(format!("magic-{}", &uuid.to_string()[..12])),
                timeout_minutes: Some(ttl / 60),
                ..Default::default()
            })
            .await
            .map_err(api)
            .with_context(|| format!("check session {uuid} before retrying create"))?;
        let mut metadata = json!({
            "provider":"createos","session":uuid.to_string(),"owner":owner,
            "image":image,"rootfs":root
        });
        if root == DEVBOX {
            metadata["runtime_source"] = json!("devbox-bootstrap");
        }
        let saved = ProviderSandbox {
            provider_id: vm.id(),
            metadata: Some(metadata),
            status: Some("running".into()),
            create_time_ms: None,
        };
        let ready: Result<()> = async {
            vm.wait_until_running(WaitOptions {
                timeout: Duration::from_secs(30),
                ..Default::default()
            })
            .await
            .map_err(api)?;
            let instance = self.lookup(&saved).await?.context("new sandbox missing")?;
            let d = instance.data();
            ensure!(
                d.shape == SHAPE
                    && d.vcpu == 2
                    && d.memory_mib == 2048
                    && d.disk_mib == 10240
                    && d.expires_at.is_some(),
                "unexpected allocation or missing expiry"
            );
            check_runtime(&instance, &saved)?;
            if root == DEVBOX {
                bootstrap(&instance).await?;
            }
            let check =
                "test -w /computer && test -x /usr/local/bin/magicmtn-sandbox-agent && /bin/pwd";
            let probe = run(
                &instance,
                "/bin/sh",
                &["-c".into(), check.into()],
                5000,
                512,
            )
            .await?;
            ensure!(
                probe.exit_code == Some(0) && probe.stdout.trim() == "/computer",
                "guest image failed readiness check"
            );
            Ok(())
        }
        .await;
        if let Err(e) = ready {
            remove(&vm).await.with_context(|| {
                format!("readiness failed and cleanup unconfirmed for {}", vm.id())
            })?;
            return Err(e);
        }
        Ok(saved)
    }
}
fn check_runtime(vm: &Instance, s: &ProviderSandbox) -> Result<()> {
    let d = vm.data();
    ensure!(
        d.status.as_str() == "running"
            && !d.ingress_enabled
            && d.ingress_url_template.is_empty()
            && d.rootfs.is_some()
            && d.rootfs.as_deref() == s.metadata.as_ref().and_then(|m| m["rootfs"].as_str()),
        "unexpected sandbox state, image or ingress"
    );
    Ok(())
}
async fn remove(vm: &Instance) -> Result<()> {
    if vm.data().status.as_str() == "destroyed" {
        return Ok(());
    }
    if vm.data().status.as_str() != "destroying" {
        match vm.destroy().await {
            Err(e) if missing(&e) => return Ok(()),
            r => r.map_err(api)?,
        }
    }
    if vm.data().status.as_str() == "destroyed" {
        return Ok(());
    }
    match vm
        .wait_until_destroyed(WaitOptions {
            timeout: Duration::from_secs(20),
            ..Default::default()
        })
        .await
    {
        Err(e) if missing(&e) => Ok(()),
        r => r.map_err(api),
    }
}
async fn bootstrap(vm: &Instance) -> Result<()> {
    let request = RunCommandRequest {
        command: "/bin/sh".into(),
        arguments: vec!["-c".into(), include_str!("bootstrap.sh").into()],
        ..Default::default()
    };
    let options = createos::ExecOptions {
        request: createos::RequestOptions {
            timeout: Some(Duration::from_secs(100)),
            disable_retry: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let result = vm
        .run_command(request, options)
        .await
        .map_err(api)
        .context("Devbox bootstrap request failed")?
        .result;
    ensure!(
        result.exit_code == 0
            && result.error_message.is_empty()
            && result.standard_output.lines().last() == Some("magicmtn-ready"),
        "MagicMtn runtime installation or verification failed"
    );
    Ok(())
}

async fn run(vm: &Instance, cmd: &str, args: &[String], ms: u64, cap: usize) -> Result<ExecResult> {
    let payload = json!([
        ms,
        cap,
        std::iter::once(cmd)
            .chain(args.iter().map(String::as_str))
            .collect::<Vec<_>>()
    ])
    .to_string();
    ensure!(payload.len() < 120000, "command too long");
    let req = RunCommandRequest {
        command: "/usr/bin/python3".into(),
        arguments: vec![
            "-I".into(),
            "-c".into(),
            include_str!("runner.py").into(),
            payload,
        ],
        ..Default::default()
    };
    let r = vm
        .run_command(req, Default::default())
        .await
        .map_err(api)?
        .result;
    ensure!(
        r.exit_code == 0 && r.error_message.is_empty(),
        "guest runner failed"
    );
    let result: ExecResult =
        serde_json::from_str(&r.standard_output).context("invalid guest response")?;
    ensure!(
        result.stdout.len() <= cap && result.stderr.len() <= cap,
        "guest output exceeds limit"
    );
    Ok(result)
}
impl ProviderSetup for Provider {
    fn configure<'a>(&'a self, o: &'a Settings) -> BoxFuture<'a, ConfiguredConnection> {
        Box::pin(async move {
            ensure!(
                o.keys().all(|key| key == "templates"),
                "unknown setup option"
            );
            let images = match o.get("templates") {
                Some(raw) => templates(raw)?,
                None => [(CANONICAL.to_owned(), DEVBOX.to_owned())].into(),
            };
            let id = self.identity().await?;
            let conn = ConfiguredConnection {
                account: id.clone(),
                configuration: [
                    (MAP.into(), serde_json::to_string(&images)?),
                    (OWNER.into(), id),
                ]
                .into(),
            };
            conn.validate()?;
            Ok(conn)
        })
    }
    fn verify(&self) -> BoxFuture<'_, String> {
        Box::pin(self.identity())
    }
}
impl SandboxBackend for Provider {
    fn create<'a>(&'a self, t: &'a str, e: &'a EgressPolicy) -> BoxFuture<'a, ProviderSandbox> {
        self.create_with_ttl(t, 300, e)
    }
    fn create_with_ttl<'a>(
        &'a self,
        t: &'a str,
        ttl: u32,
        e: &'a EgressPolicy,
    ) -> BoxFuture<'a, ProviderSandbox> {
        Box::pin(self.launch(t, ttl, e))
    }
    fn create_computer<'a>(
        &'a self,
        t: &'a str,
        ttl: u32,
        a: &'a ComputerAllocation,
        e: &'a EgressPolicy,
    ) -> BoxFuture<'a, ProviderSandbox> {
        Box::pin(async move {
            ensure!(offering().supports(a), "unsupported CreateOS allocation");
            self.launch(t, ttl, e).await
        })
    }
    fn status<'a>(&'a self, s: &'a ProviderSandbox) -> BoxFuture<'a, SandboxState> {
        Box::pin(async move {
            let Some(vm) = self.lookup(s).await? else {
                return Ok(SandboxState::Missing);
            };
            Ok(match vm.data().status.as_str() {
                "running" => SandboxState::Running,
                "destroyed" => SandboxState::Missing,
                "paused" | "error" | "failed" => SandboxState::Stopped,
                _ => bail!("sandbox state is transitional or unknown"),
            })
        })
    }
    fn terminate<'a>(&'a self, s: &'a ProviderSandbox) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if let Some(vm) = self.lookup(s).await? {
                remove(&vm).await?
            }
            Ok(())
        })
    }
    fn exec<'a>(
        &'a self,
        s: &'a ProviderSandbox,
        cmd: &'a str,
        args: &'a [String],
    ) -> BoxFuture<'a, String> {
        Box::pin(async move {
            let r = self.exec_bounded(s, cmd, args, 30000, 16384).await?;
            ensure!(!r.timed_out, "command timed out");
            ensure!(
                r.exit_code == Some(0),
                "command failed with status {:?}",
                r.exit_code
            );
            Ok(r.stdout)
        })
    }
    fn exec_bounded<'a>(
        &'a self,
        s: &'a ProviderSandbox,
        cmd: &'a str,
        args: &'a [String],
        ms: u64,
        cap: usize,
    ) -> BoxFuture<'a, ExecResult> {
        Box::pin(async move {
            ensure!(
                (1..=30000).contains(&ms) && (1..=16384).contains(&cap),
                "unsupported execution limits"
            );
            ensure!(
                !cmd.is_empty()
                    && cmd.len() <= 256
                    && !cmd.contains('\0')
                    && args.len() <= 32
                    && args.iter().all(|s| s.len() <= 2048 && !s.contains('\0')),
                "invalid command"
            );
            let vm = self.lookup(s).await?.context("missing sandbox")?;
            check_runtime(&vm, s)?;
            run(&vm, cmd, args, ms, cap).await
        })
    }
    fn ssh<'a>(&'a self, _: &'a ProviderSandbox) -> BoxFuture<'a, ()> {
        Box::pin(async { bail!("SSH unavailable") })
    }
    fn scp<'a>(
        &'a self,
        _: &'a ProviderSandbox,
        _: &'a Path,
        _: &'a Path,
        _: ScpDirection,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async { bail!("SCP unavailable") })
    }
}

#[cfg(test)]
mod tests;
