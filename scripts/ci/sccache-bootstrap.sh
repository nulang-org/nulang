#!/usr/bin/env bash
set -euo pipefail
name=sccache-v0.17.0-x86_64-unknown-linux-musl
digest=67c4a96dd237c1f518f6b36083f270f9976d516f1e57fce891755ea782e50006
verify() {
  printf '%s  %s\n' "$digest" "$1" | sha256sum --check --status || { echo "sccache checksum verification failed" >&2; return 1; }
}
case "${1:-install}" in
 disabled) exit 0 ;;
 verify) verify "$2"; exit ;;
 install) ;;
 *) exit 2 ;;
esac
if [[ "${SCCACHE_ENABLED:-1}" == 0 || "$(uname -m)" != x86_64 ]]; then exit 0; fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
if ! curl --fail --silent --show-error --location --connect-timeout 10 --max-time 120 "https://github.com/mozilla/sccache/releases/download/v0.17.0/$name.tar.gz" -o "$tmp/archive"; then
 echo "sccache download unavailable; compiling without cache" >&2
 exit 0
fi
verify "$tmp/archive"
dest=$(mktemp -d "${TMPDIR:-/tmp}/sccache-0.17.0.XXXXXXXX")
tar -xOf "$tmp/archive" "$name/sccache" > "$dest/sccache"
chmod 700 "$dest/sccache"
"$dest/sccache" --version >&2
printf '%s\n' "$dest/sccache"
