#!/bin/sh
# Invoked as root only on freshly allocated devbox:1 guests.
set -eu
revision=a42f0f49baf28bebbcb60bf724b1a9ae17c2bb6e
export PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin
test "$(id -u)" = 0
test "$(uname -m)" = x86_64
id sandbox >/dev/null 2>&1 || useradd --create-home --shell /bin/bash sandbox
install -d -m 0755 -o sandbox -g sandbox /computer
install -d -m 0700 -o sandbox -g sandbox /home/sandbox/.codex
install -d /opt/magicmtn /opt/pi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
echo "Downloading MagicMtn"
curl -fsSL --max-time 40 --retry 1 "https://codeload.github.com/useMagicMtn/magicmtn/tar.gz/$revision" -o "$work/source.tar.gz"
tar -xzf "$work/source.tar.gz" -C "$work" --strip-components=1 --wildcards '*/runtime/*' '*/images/canonical/package*.json'
cp -R "$work/runtime" /opt/magicmtn/
cp "$work"/images/canonical/package*.json /opt/pi/
echo "Installing tools"
cd /opt/pi
npm ci --cache "$work/npm-cache" --maxsockets=4 --omit=dev --ignore-scripts --no-audit --no-fund --loglevel=error --fetch-retries=1
for tool in pi opencode codex claude; do
    ln -sf "/opt/pi/node_modules/.bin/$tool" "/usr/local/bin/$tool"
done
install -m 0755 node_modules/@opencode/cli-linux-x64-baseline/bin/opencode node_modules/@opencode/cli/bin/opencode.exe
ln -sf /opt/pi/node_modules/@anthropic-ai/claude-code-linux-x64/claude /usr/local/bin/claude
echo "Installing supervisor"
# Devbox exposes root-private asdf shims. Publish only Node and npm.
install -m 0755 "$(command -v node)" /opt/pi/node
npm_dir=$(dirname "$(dirname "$(readlink -f "$(command -v npm)")")")
cp -R "$npm_dir" /opt/pi/npm
ln -sf /opt/pi/node /usr/local/bin/node
ln -sf /opt/pi/npm/bin/npm-cli.js /usr/local/bin/npm
ln -sf /opt/pi/npm/bin/npx-cli.js /usr/local/bin/npx
# Ubuntu has system Python but no ensurepip. Use Devbox pip to seed a
# system-Python venv, then run upstream's installer with that venv ready.
venv=/opt/magicmtn/venv
/usr/bin/python3 -m venv --without-pip "$venv"
python3 -m pip --python "$venv/bin/python3" install --disable-pip-version-check --no-cache-dir pip==26.1.2
ln -sf /usr/bin/python3 /usr/local/bin/python3
ln -sf /usr/bin/python3 /usr/local/bin/python
sed '/^python3 -m venv /d' /opt/magicmtn/runtime/install.sh > "$work/install.sh"
sh "$work/install.sh"
test -x /usr/local/bin/magicmtn-sandbox-agent
runuser -u sandbox -- pi --version
runuser -u sandbox -- opencode --version
echo "magicmtn-ready"
