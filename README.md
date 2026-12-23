# CreateOS Sandbox for MagicMtn

Create and manage private Linux VMs from MagicMtn and run commands on them through the [CreateOS Rust SDK](https://github.com/NodeOps-app/createos-rust-sdk). CreateOS publishes the provider on the [MagicMtn Registry](https://magicmtn.ai/registry/createos).

## Install from the MagicMtn Registry

Use [MagicMtn CLI](https://github.com/useMagicMtn/magicmtn#install-the-magicmtn-cli) 1.6.0 or later on Apple Silicon macOS or Linux (x86-64 or ARM64). Linux hosts also need the `ca-certificates` package.

```sh
magic provider install createos
magic provider list
```

Installation requires no MagicMtn sign-in or CreateOS API key. To uninstall, run `magic provider uninstall createos`.

Creating a VM requires **explicit unrestricted outbound access**. Public ingress stays off. The provider rejects restricted requests before allocating a VM.

## Use Devbox without building an image

By default, the provider boots CreateOS `devbox:1` and installs the [pinned MagicMtn runtime](https://github.com/useMagicMtn/magicmtn/tree/a42f0f49baf28bebbcb60bf724b1a9ae17c2bb6e/runtime) at creation. Each VM downloads source from GitHub and packages from npm and PyPI. Startup time counts against the VM lifetime. The installer runs as root before user commands, then checks Pi and OpenCode as the non-root sandbox user. Failed initialization triggers VM deletion.

This mode uses the [Linux AMD64 Canonical digest](https://github.com/useMagicMtn/magicmtn/blob/a42f0f49baf28bebbcb60bf724b1a9ae17c2bb6e/core/data/canonical-image.json) as a compatibility selector. The actual rootfs is Ubuntu Devbox, recorded in sandbox metadata. The provider does **not** pull or attest the Canonical OCI filesystem. Use a verified prepared template when exact image identity matters. Other digests are rejected before allocation.

## Run a live test with a CreateOS account

Start `magic server start --ttl-seconds 300` in another terminal for a five-minute test lifetime. On a host that permits credentialed use, save the following JSON with your CreateOS API key in `~/.config/createos-magic/credentials.json` with permissions 0600. The key must allow identity lookup, sandbox listing, creation, inspection, execution and deletion.

```json
{"CREATEOS_API_KEY":"YOUR_CREATEOS_API_KEY"}
```

```sh
image='ghcr.io/usemagicmtn/canonical@sha256:b4aab47271dfb8fe2187aea01989da1183e463b825b846231b40b5983db54f4d'
magic provider configure createos --local --secret-file "$HOME/.config/createos-magic/credentials.json"
magic provider verify createos --local
```

Setup and verification read the account identity without allocating a VM. To rotate a key, repeat configuration for the same CreateOS user.

**The following example creates a billable VM.** Use a workspace that allows unrestricted egress. Each `magic computer exec` call returns JSON. Expect exit code 0 and stdout values of `/computer`, `sandbox` and the Pi version. The subshell terminates the VM on exit.

```sh
(
  set -eu
  id=$(magic computer new --local --provider createos --image "$image" \
    --vcpu 2 --ram 2 --disk 10 --unrestricted)
  trap 'magic computer terminate --local "$id" --yes' EXIT
  magic computer show --local "$id"
  magic computer exec --local "$id" -- /bin/pwd
  magic computer exec --local "$id" -- id -un
  magic computer exec --local "$id" -- pi --version
)
```

## Optional prepared templates

For an existing image, set `image` to the pinned OCI reference and `rootfs` to the matching ready CreateOS template ID. Add `--option "templates={\"$image\":\"$rootfs\"}"`. An explicit map replaces the default mapping. The template must already provide the sandbox user, writable /computer, /usr/bin/python3, /bin/sh, /bin/pwd and /usr/local/bin/magicmtn-sandbox-agent. Verify the digest-to-template mapping yourself. The provider checks the reported rootfs ID and guest readiness.

## Limits and recovery

- The only offering is `s-2vcpu-2gb` with 10 GiB of disk. TTL must be 120–86,400 seconds in whole minutes. The default when omitted is five minutes.
- Commands run in `/computer` with literal arguments. Bounded execution supports up to 30 seconds and 16 KiB per output stream. A timeout kills the command's process group. Detached processes can survive until VM deletion.
- If creation returns an ambiguous error, check `createos sandbox list --label magicmtn_session=SESSION_UUID` before retrying. Inspect the matching VM and remove it with `createos sandbox rm SANDBOX_ID --yes` if needed. Never replay a command automatically after a transport failure.
- SSH, file transfer, inference and public ingress are outside this release.

## Build and test from source (optional)

Build the provider archive on the machine where you plan to run it. You need Git, Rust 1.98 or later with Cargo, Python 3.11+, CMake and a C compiler. The first build downloads dependencies. These tests use a local mock API and a temporary MagicMtn registry. They require no API key or MagicMtn CLI and create no billable VMs.

```sh
git clone https://github.com/NodeOps-app/magicmtn-createos-sandbox.git
cd magicmtn-createos-sandbox
cargo test --locked
package=$(./package.sh)
echo "$package"
cargo test --locked --test package -- --ignored
```

The first test run checks the provider against the mock API. It skips the package test until the archive exists. The last command should report `install_and_discover ... ok`. This confirms that MagicMtn's framework can install the archive and discover the provider. See [CONTRIBUTING.md](CONTRIBUTING.md) for development checks.

### Install the local build

Stop the local MagicMtn server first. In the same terminal, run the following commands. If you opened another terminal, return to the repository and run `package=$(./package.sh)` again.

```sh
magic provider install --file "$package"
magic provider list
```

For version 0.2.1, expect `Installed createos 0.2.1 (macos-aarch64)` followed by `createos 0.2.1` on Apple Silicon. Neither command requires a CreateOS key.

We tested provider 0.2.1 on Apple Silicon macOS with MagicMtn CLI 1.6.0 (local build) and 2.0.0 (Registry install). Both tests covered installation, configuration, account verification, computer creation, status, command execution and termination. See the [provider plan](PLAN.md) for validation steps. Licensed under [Apache 2.0](LICENSE).
