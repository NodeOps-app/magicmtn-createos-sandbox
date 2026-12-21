# CreateOS Sandbox for MagicMtn

Run commands on private Linux VMs using the [CreateOS Rust SDK](https://github.com/NodeOps-app/createos-rust-sdk). This local preview supports computer creation, status, command execution and termination. It requires **explicit unrestricted outbound access**. Public ingress stays off. Restricted requests fail before allocation.

The tested package target is Apple Silicon macOS. The MagicMtn framework host accepted the local archive. A full CLI session with a MagicMtn agent image remains unverified. The provider has no Registry listing yet.

## Install locally

Use a MagicMtn host supporting protocol 4, credentialed providers and computer egress. Build the package using [CONTRIBUTING.md](CONTRIBUTING.md). With the local MagicMtn server stopped, run these commands on Apple Silicon.

```sh
magic provider install --file ./dist/createos-0.2.1-macos-aarch64.tar.gz
magic provider list
```

Discovery should show `createos` without contacting CreateOS. Some hosts require a Registry release for credential configuration. Local package installation alone does not establish that the host will authorize a key.

## Use Devbox without building an image

By default, the provider boots CreateOS `devbox:1` and installs the [pinned MagicMtn runtime](https://github.com/useMagicMtn/magicmtn/tree/a42f0f49baf28bebbcb60bf724b1a9ae17c2bb6e/runtime) at creation. Each VM downloads source from GitHub and packages from npm and PyPI. Startup time counts against the VM lifetime. The installer runs as root before user commands, then checks Pi and OpenCode as the non-root sandbox user. Failed initialization triggers VM deletion.

This mode uses the [Linux AMD64 Canonical digest](https://github.com/useMagicMtn/magicmtn/blob/a42f0f49baf28bebbcb60bf724b1a9ae17c2bb6e/core/data/canonical-image.json) as a compatibility selector. The actual rootfs is Ubuntu Devbox, recorded in sandbox metadata. The provider does **not** pull or attest the Canonical OCI filesystem. Use a verified prepared template when exact image identity matters. Other digests are rejected before allocation.

## Configure and run

Start `magic server start` in another terminal. On a host that permits credentialed use, store a CreateOS API key in a private file outside the checkout with permissions 0600. The key must allow identity lookup, sandbox listing, creation, inspection, execution and deletion.

```json
{"CREATEOS_API_KEY":"YOUR_CREATEOS_API_KEY"}
```

```sh
image='ghcr.io/usemagicmtn/canonical@sha256:b4aab47271dfb8fe2187aea01989da1183e463b825b846231b40b5983db54f4d'
magic provider configure createos --local --secret-file "$HOME/.config/createos-magic/credentials.json"
magic provider verify createos --local
```

Setup and verification read the account identity without allocating a VM. To rotate a key, repeat configuration for the same CreateOS user.

**The following example creates a billable VM.** Use a workspace that allows unrestricted egress. Expect `/computer` as output.

```sh
(
  set -eu
  id=$(magic computer new --local --provider createos --image "$image" \
    --vcpu 2 --ram 2 --disk 10 --unrestricted)
  trap 'magic computer terminate --local "$id" --yes' EXIT
  magic computer exec --local "$id" -- /bin/pwd
)
```

## Optional prepared templates

For an existing image, set `image` to the pinned OCI reference and `rootfs` to the matching ready CreateOS template ID. Add `--option "templates={\"$image\":\"$rootfs\"}"`. An explicit map replaces the default mapping. The template must already provide the sandbox user, writable /computer, /usr/bin/python3, /bin/sh, /bin/pwd and /usr/local/bin/magicmtn-sandbox-agent. Verify the digest-to-template mapping yourself. The provider checks the reported rootfs ID and guest readiness.

## Limits and recovery

- The only offering is `s-2vcpu-2gb` with 10 GiB of disk. TTL must be 120–86,400 seconds in whole minutes. The default when omitted is five minutes.
- Commands run in `/computer` with literal arguments. Bounded execution supports up to 30 seconds and 16 KiB per output stream. A timeout kills the command's process group. Detached processes can survive until VM deletion.
- If creation returns an ambiguous error, check `createos sandbox list --label magicmtn_session=SESSION_UUID` before retrying. Inspect the matching VM and remove it with `createos sandbox rm SANDBOX_ID --yes` if needed. Never replay a command automatically after a transport failure.
- SSH, file transfer, inference and public ingress are outside this release.

See the [onboarding plan](PLAN.md) for remaining validation and publication steps. Licensed under [Apache 2.0](LICENSE).
