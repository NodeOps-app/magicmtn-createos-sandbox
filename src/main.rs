use anyhow::{Result, bail};
use magicmtn_provider_createos::{Provider, capabilities};
use magicmtn_sdk::{
    BoxFuture, SandboxBackend,
    plugin::{CredentialSpec, Operation, Value},
    provider_setup::{ConfigurationOption, SetupSpec},
};
use std::sync::Arc;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let setup = SetupSpec {
        options: [(
            "templates".into(),
            ConfigurationOption {
                description:
                    "Optional image-to-rootfs JSON map. Defaults to Devbox with the pinned runtime"
                        .into(),
                default: None,
            },
        )]
        .into(),
    };
    magicmtn_provider_framework::run_credentialed_with_setup(
        "createos",
        env!("CARGO_PKG_VERSION"),
        capabilities(),
        CredentialSpec {
            fields: vec!["CREATEOS_API_KEY".into()],
        },
        setup,
        |credentials| async move {
            let backend = Arc::new(Provider::new(credentials)?);
            let handler = backend.clone();
            let dispatch = move |op| -> BoxFuture<'static, Value> {
                let p = handler.clone();
                Box::pin(async move {
                    Ok(match op {
                        Operation::ComputerCreate {
                            template,
                            ttl_seconds,
                            allocation,
                            egress,
                        } => Value::Sandbox(
                            p.create_computer(&template, ttl_seconds, &allocation, &egress)
                                .await?,
                        ),
                        Operation::SandboxCreate {
                            template,
                            ttl_seconds,
                            egress,
                        } => Value::Sandbox(
                            p.create_with_ttl(&template, ttl_seconds.unwrap_or(300), &egress)
                                .await?,
                        ),
                        Operation::SandboxStatus { sandbox } => {
                            Value::SandboxStatus(p.status(&sandbox).await?)
                        }
                        Operation::SandboxTerminate { sandbox } => {
                            p.terminate(&sandbox).await?;
                            Value::Done
                        }
                        Operation::SandboxExec {
                            sandbox,
                            command,
                            args,
                        } => Value::Text(p.exec(&sandbox, &command, &args).await?),
                        Operation::SandboxExecBounded {
                            sandbox,
                            command,
                            args,
                            timeout_ms,
                            max_output_bytes,
                        } => Value::Exec(
                            p.exec_bounded(&sandbox, &command, &args, timeout_ms, max_output_bytes)
                                .await?,
                        ),
                        _ => bail!("unsupported CreateOS operation"),
                    })
                })
            };
            Ok((backend, dispatch))
        },
    )
    .await
}
