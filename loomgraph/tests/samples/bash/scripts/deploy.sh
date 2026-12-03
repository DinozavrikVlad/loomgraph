#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$HERE/../lib/log.sh"

build() {
  log "building"
  check
}

build
bash "$HERE/notify.sh" "done"
