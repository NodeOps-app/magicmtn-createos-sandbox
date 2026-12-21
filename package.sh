#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --release --locked
python3 - <<'PY'
import hashlib, io, json, platform, tarfile, tomllib
from pathlib import Path

crate = tomllib.loads(Path("Cargo.toml").read_text())["package"]
binary = Path("target/release") / crate["name"]
os = {"Darwin": "macos", "Linux": "linux"}[platform.system()]
arch = {"arm64":"aarch64","aarch64":"aarch64","x86_64":"x86_64"}[platform.machine()]
meta = dict(name="createos", version=crate["version"], os=os, arch=arch,
            protocol_version=crate["metadata"]["magicmtn"]["protocol-version"],
            sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
dest = Path("dist") / f"createos-{meta['version']}-{os}-{arch}.tar.gz"
dest.parent.mkdir(exist_ok=True)
with tarfile.open(dest, "w:gz", format=tarfile.USTAR_FORMAT) as archive:
    raw = json.dumps(meta).encode()
    info = tarfile.TarInfo("package.json")
    info.size = len(raw)
    archive.addfile(info, io.BytesIO(raw))
    archive.add(binary, "provider")
    archive.add("LICENSE")
print(dest)
PY
