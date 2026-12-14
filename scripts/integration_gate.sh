#!/usr/bin/env bash
set -euo pipefail

repo_root=$(git rev-parse --show-toplevel)
cd "$repo_root"

for command in cargo cargo-audit python3 bun actionlint docker openssl; do
  if ! command -v "$command" >/dev/null 2>&1; then
    echo "Integration gate requires '$command' on PATH." >&2
    exit 1
  fi
done

start_tree=$(bun --no-env-file scripts/gate_receipt.ts start-tree)

cid_dir=""

# Docker writes the ID after creation, before startup can fail or be interrupted.
# A name alone never proves that this invocation created the container.
container_id() {
  local id
  [[ -f "$1" ]] || return 1
  id=$(<"$1") || return 1
  [[ "$id" =~ ^[0-9a-f]{64}$ ]] || return 1
  printf '%s\n' "$id"
}

clean_workspace_artifacts() {
  cargo clean --package ironflow
}

cleanup() {
  gate_status=$?
  trap - EXIT INT TERM

  local file id
  if [[ -n "$cid_dir" ]]; then
    for file in "$cid_dir/redis" "$cid_dir/postgres"; do
      if id=$(container_id "$file"); then
        docker rm -f -v "$id" >/dev/null 2>&1 || echo "Warning: could not remove gate container $id." >&2
      fi
      rm -f -- "$file" || true
    done
    rmdir "$cid_dir" || true
  fi

  echo "[integration] removing gate-owned IronFlow artifacts"
  if ! clean_workspace_artifacts; then
    echo "Warning: could not remove gate-owned IronFlow artifacts." >&2
  fi

  exit "$gate_status"
}

trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

echo "[integration] pruning stale IronFlow artifacts"
clean_workspace_artifacts
export CARGO_INCREMENTAL=0

echo "[integration] formatting and repository policies"
cargo fmt --all -- --check
git diff --check
python3 -B -m unittest discover -s scripts/tests -p 'test_*.py' -v
python3 -B scripts/check_module_size.py
bun run scripts/validate_skills.ts
bun run scripts/issues_registry.ts check
bun test scripts/tests/*.test.ts
actionlint .github/workflows/*.yml

echo "[integration] default Rust gates"
cargo check --all-targets
cargo clippy --all-targets -- -D warnings
# The non-Unix rooted writer and its callers, compiled on this host (IF-218).
cargo clippy --lib -- --cfg ironflow_portable_writer -D warnings
bun --no-env-file scripts/test_rust_targets.ts
cargo test --doc
cargo audit --deny warnings
bun --no-env-file scripts/check_licenses.ts
bun --no-env-file scripts/third_party_notices.ts check

echo "[integration] feature-enabled Rust gates"
cargo check --all-targets --features postgres,redis,cjk-fonts
cargo clippy --all-targets --features postgres,redis,cjk-fonts -- -D warnings

# Use the artifact from this invocation, including custom target directories and triples.
build_cli() {
  cargo build --bin ironflow --message-format=json-render-diagnostics "$@" | python3 -c '
import json, os, sys
paths = []
for line in sys.stdin:
    event = json.loads(line)
    if event.get("reason") != "compiler-artifact":
        continue
    target = event["target"]
    if target["name"] == "ironflow" and "bin" in target["kind"] and not event["profile"]["test"]:
        paths.append(event["executable"])
if len(paths) != 1 or not paths[0] or not os.path.isabs(paths[0]) or not os.path.isfile(paths[0]) or not os.access(paths[0], os.X_OK):
    sys.exit("Cargo did not report one executable IronFlow binary")
print(paths[0])
'
}

echo "[integration] release build and Lua examples"
release_cli=$(build_cli --release)
example_count=0
example_failures=0
while IFS= read -r -d '' flow; do
  example_count=$((example_count + 1))
  if ! "$release_cli" validate "$flow"; then
    echo "Example validation failed: $flow" >&2
    example_failures=$((example_failures + 1))
  fi
done < <(find examples -type f -name '*.lua' -print0)
if (( example_failures > 0 )); then
  echo "$example_failures of $example_count Lua examples failed validation." >&2
  exit 1
fi
echo "Validated $example_count Lua examples."

if [[ "${IRONFLOW_TEST_PUBLIC_TLS:-0}" == "1" ]]; then
  echo "[integration] opt-in public TLS acceptance"
  bun --no-env-file scripts/test_public_tls.ts "$release_cli"
fi

container_suffix="$$"
# One PostgreSQL major for the gate, CI, the TLS fixture and the replica stack (IF-263).
postgres_image="postgres:19-alpine"
postgres_password=$(python3 -c 'import secrets; print(secrets.token_urlsafe(32))')

echo "[integration] disposable Redis and PostgreSQL"
docker pull redis:latest
docker pull "$postgres_image"
cid_dir=$(mktemp -d "${TMPDIR:-/tmp}/ironflow-gate.XXXXXXXX")
docker run -d --cidfile "$cid_dir/redis" --name "ironflow-integration-redis-$container_suffix" \
  -p 127.0.0.1::6379 redis:latest >/dev/null
redis_container=$(container_id "$cid_dir/redis")
docker run -d --cidfile "$cid_dir/postgres" --name "ironflow-integration-postgres-$container_suffix" \
  -e POSTGRES_DB=ironflow_test \
  -e POSTGRES_USER=postgres \
  -e "POSTGRES_PASSWORD=$postgres_password" \
  -p 127.0.0.1::5432 "$postgres_image" >/dev/null
postgres_container=$(container_id "$cid_dir/postgres")

for _ in {1..60}; do
  if docker exec "$redis_container" redis-cli ping 2>/dev/null | grep -q PONG; then break; fi
  sleep 1
done
if ! docker exec "$redis_container" redis-cli ping 2>/dev/null | grep -q PONG; then
  echo "Disposable Redis did not become ready." >&2
  exit 1
fi

for _ in {1..60}; do
  if docker exec "$postgres_container" pg_isready -U postgres -d ironflow_test >/dev/null 2>&1; then break; fi
  sleep 1
done
if ! docker exec "$postgres_container" pg_isready -U postgres -d ironflow_test >/dev/null 2>&1; then
  echo "Disposable PostgreSQL did not become ready." >&2
  exit 1
fi

redis_port=$(docker port "$redis_container" 6379/tcp | awk -F: 'NR == 1 { print $NF }')
postgres_port=$(docker port "$postgres_container" 5432/tcp | awk -F: 'NR == 1 { print $NF }')
if [[ -z "$redis_port" || -z "$postgres_port" ]]; then
  echo "Could not determine disposable storage ports." >&2
  exit 1
fi

IRONFLOW_REDIS_TEST_URL="redis://127.0.0.1:$redis_port" \
IRONFLOW_REDIS_TEST_REQUIRED=1 \
IRONFLOW_REDIS_RESPONSE_TIMEOUT_MS=5000 \
IRONFLOW_POSTGRES_TEST_REQUIRED=1 \
DATABASE_URL="postgres://postgres:$postgres_password@127.0.0.1:$postgres_port/ironflow_test" \
  bun --no-env-file scripts/test_rust_targets.ts --features postgres,redis,cjk-fonts -- --test-threads=1

echo "[integration] TLS-only storage and certificate rejection"
storage_cli=$(build_cli --features postgres,redis,cjk-fonts)
bun --no-env-file scripts/test_store_tls.ts "$storage_cli"

# IF-172: the develop pre-push hook accepts this receipt instead of re-running
# the gate inside the push's SSH session, which GitHub closes before it ends.
echo "[integration] recording the gate receipt"
bun --no-env-file scripts/gate_receipt.ts write "$start_tree"

echo "IronFlow full integration gate passed."
