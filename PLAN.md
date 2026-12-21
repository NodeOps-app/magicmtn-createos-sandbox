# CreateOS Sandbox provider for MagicMtn

Ship a provider named `createos` that lets a MagicMtn user configure an API key, launch a Linux computer from a pinned image, execute commands, check its state and terminate it. Start with one tested machine size. Defer inference, web search, file transfer, snapshots, pause/resume and public ingress.

## 1. Prove the CreateOS contract first

Use the CreateOS API schema and a disposable development account to resolve the questions below before freezing the provider interface. The installed CreateOS CLI v0.0.40 describes the options below. Confirm their API equivalents with live tests. Record sanitized request and response fixtures for CI.

| Decision | Evidence required to ship |
| --- | --- |
| Account identity | Use Client::who_am_i() and verify that user_id identifies the intended account across key rotations. Rotating the key must preserve the connection. Verification must never allocate a VM. |
| Image and size | Build one rootfs with the E2B reference layout. Map a pinned OCI digest to an immutable CreateOS rootfs ID. Confirm the actual vCPU, RAM and disk returned for one shape. Advertise only that allocation. |
| Egress | The CLI documents that omitting destinations allows all traffic. Never translate restricted mode to an empty CreateOS allowlist. Prove deny-all enforcement before supporting restricted mode. Test exact HTTPS destination policies separately. Reject missing or unsupported policies before allocation. Keep public ingress off in every mode. |
| Lifetime | The CLI accepts 2–1,440 whole minutes including paused time. Check API precision. If identical, accept only multiples of 60 seconds from 120 through 86,400. Reject other requests before creation. Check the host's default TTL and test automatic expiry. |
| Retry safety | Check for a server-side idempotency key or unique name constraint. Scope creation by account and session UUID. Labels help reconciliation but cannot prevent concurrent duplicates. If the result is uncertain, reconcile or report the ambiguity without replaying create. |
| Command execution | Confirm literal argv, working directory, guest user, separate streams, exit status and remote cancellation. If buffered exec cannot bound execution, test the managed process API with streaming and termination. |

**First milestone** — Demonstrate one private VM running `/bin/pwd` as the intended user in `/computer`, then remove it and verify absence. Use a short expiry and cleanup on every failure path. If deny-all is unavailable, test only with explicit unrestricted permission and confirm whether MagicMtn accepts that limitation before release.

## 2. Build the Rust provider

The [SDK source manifest](https://github.com/NodeOps-app/createos-rust-sdk/blob/main/Cargo.toml) declares createos 0.2.0 and Rust 1.98. Verify the published crate and resolve dependencies with MagicMtn before pinning. The following mapping comes from source inspection and still needs live tests.

| Provider task | Rust SDK |
| --- | --- |
| Verify and inspect catalog | `who_am_i()`, `shapes()`, `root_file_systems()` |
| Provision | `create_sandbox()` with `CreateSandboxRequest`, then `wait_until_running()`. Empty `egress_rules` is omitted during serialization. |
| Reconnect and check status | `Client::sandbox()` and `Instance::refresh()` |
| Execute | `run_command()` or `stream_command()` with literal arguments and `ExecOptions::cwd`. Test remote cancellation separately from transport timeouts. |
| Remove | `destroy()` and `wait_until_destroyed()` |

Review [client](https://github.com/NodeOps-app/createos-rust-sdk/blob/main/src/client.rs), [instance](https://github.com/NodeOps-app/createos-rust-sdk/blob/main/src/instance.rs) and [request models](https://github.com/NodeOps-app/createos-rust-sdk/blob/main/src/models.rs) against the selected version.

- Scaffold `magicmtn-provider-createos` with `magicmtn-sdk` and `magicmtn-provider-framework`. Pin compatible versions and use the framework host feature in integration tests. The E2B reference declares protocol 4. Check against the target MagicMtn CLI and server.
- In `src/main.rs`, register sandboxing only. Keep discovery offline and credential-free. Implement `ProviderSetup` with brokered `CREATEOS_API_KEY`. Store only nonsecret settings such as verified user ID and the image map. Keep the key out of guest environments, logs and errors.
- In `src/createos.rs`, wrap the [official CreateOS Rust SDK](https://github.com/NodeOps-app/createos-rust-sdk). Pass the brokered key to Client::builder().api_key(...). Use direct HTTP only for confirmed SDK gaps. Isolate authentication, request deadlines, response limits and error mapping here. Keep local CLI login state independent of the plugin.
- In `src/lib.rs`, implement `SandboxBackend`. Advertise only tested operations and policies.

| MagicMtn operation | Implementation and failure behavior |
| --- | --- |
| Create, create_with_ttl, create_computer | Parse `image:<pinned OCI reference>\|<session UUID>`. Validate image, allocation, policy and TTL before spending. Label the VM with provider and session, wait for readiness, verify image, allocation, private ingress, sandbox user, writable `/computer`, Python 3 and executable `/usr/local/bin/magicmtn-sandbox-agent`. Clean up a newly created VM if validation fails. |
| Status | Resolve the saved VM ID, recheck account and session ownership and map observed states to SDK states. Distinguish deletion from authorization and network failures. |
| Exec and ExecBounded | Recheck ownership. Pass literal arguments in `/computer`. Honor caller limits, using E2B's 30 seconds and 16 KiB per stream as proposed ceilings. Return exit code, timeout and truncation accurately. Never automatically replay a command. |
| Terminate | Verify ownership before deletion. Treat confirmed absence as success. Retry safely and surface unresolved cleanup with a VM identifier. |

## 3. Test the packaged workflow

1. Run formatting, Clippy, Rust unit tests and framework host tests against a mock API. Cover offline discovery, invalid credentials, mismatched identity, rejected requests with zero creates, duplicate sessions, lost responses, readiness failure, nonzero exit, literal shell characters, output limits, timeout and repeated termination.
2. Build a local tarball for each claimed platform. Stop the local server, run `magic provider install --file ./provider.tar.gz` and `magic provider list`, then restart the server.
3. Configure from a private credentials file and the tested image map. Run `magic provider verify createos --local`. Confirm no VM was created. Launch with `magic computer new --local --provider createos` plus the verified image, size and explicit network mode. Run `magic computer exec --local "$id" -- /bin/pwd` and expect `/computer`.
4. Verify status, network behavior and timeout cancellation. Terminate with `magic computer terminate --local "$id" --yes`. Check the CreateOS inventory for leftover session labels after success and injected failures. Run expiry separately. Keep live tests opt-in because they incur usage charges.

## 4. Submit to the Registry

- Write a README with supported platforms, prerequisites, image preparation, billing, network limitations, installation, key rotation, a working example and cleanup. Link CONTRIBUTING.md with build, test and packaging instructions.
- Choose an open-source license, include LICENSE, publish the repository under the approved organization and check signed-out access.
- Open the [provider submission issue](https://github.com/useMagicMtn/provider-sdk/issues/new?template=provider-submission.yml) titled “CreateOS Sandbox”. Supply the credited organization, description “Run commands in isolated Linux computers on CreateOS Sandbox”, capability **Sandboxing** and public repository root URL. After approval, repeat the walkthrough from a clean registry install.

## References

[MagicMtn onboarding guide](https://magicmtn.ai/docs/providers/add-a-provider/) · [E2B implementation](https://github.com/useMagicMtn/provider-e2b/blob/main/src/lib.rs) · [E2B setup](https://github.com/useMagicMtn/provider-e2b) · [E2B development notes](https://github.com/useMagicMtn/provider-e2b/blob/main/CONTRIBUTING.md)
