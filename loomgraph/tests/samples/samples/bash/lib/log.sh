# shellcheck shell=bash
log() {
  echo "$*" >&2
}

die() {
  log "$*"
  exit 1
}
