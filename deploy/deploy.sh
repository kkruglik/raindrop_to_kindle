#!/usr/bin/env bash
# Run on the VM: pulls the latest code, builds it, installs the binary and restarts the service.
set -euo pipefail

cd "$(dirname "$0")/.."

git pull --ff-only
SQLX_OFFLINE=true cargo build --release

sudo install -m 755 target/release/raindrop_to_kindle /usr/local/bin/raindrop_to_kindle
sudo systemctl restart raindrop_to_kindle

sleep 2
systemctl status raindrop_to_kindle --no-pager
