#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
root="$PWD"
mkdir -p .100x/cli-replay/fixture/legacy .100x/cli-replay/project
scratch="$root/.100x/cli-replay"
cargo build --locked --manifest-path apps/cli-rust/Cargo.toml

# Apply the isolated test-profile hooks to the published TypeScript CLI before recording.
reference_commit=70d49cf51f248f66bd63cba1aa2452a8da4c1769
reference="$root/.100x/cli-reference-$reference_commit"
if ! git cat-file -e "$reference_commit^{commit}" 2>/dev/null; then
  echo 'The CLI comparison needs the published v2.3.0 tag. Fetch it before running this check.' >&2
  exit 1
fi
mkdir -p "$reference"
git archive "$reference_commit" | tar -x -C "$reference"
(
  cd "$reference"
  patch -p1 < "$root/verify/reference/cli-test-profile.patch"
  bun install --frozen-lockfile --ignore-scripts --filter @tray-link/cli
  bun build apps/cli/src/index.ts --target=node --format=cjs --outfile "$scratch/reference.cjs"
)

bun -e '
  const [input, output, project] = process.argv.slice(1)
  const data = await Bun.file(input).json()
  data.projects[0].path = project
  await Bun.write(output, JSON.stringify(data, null, "\t") + "\n")
' verify/cli-config-fixture.json "$scratch/fixture/config.json" "$scratch/project"
: > "$scratch/fixture/config.lock"
cp verify/cli-legacy-fixture.json "$scratch/fixture/legacy/config.json"
cat > "$scratch/run.sh" <<'BASH'
#!/usr/bin/env bash
set -euo pipefail

base=$(cd "$(dirname "$0")" && pwd)
export TRAY_LINK_PREVIEW_CONFIG_DIR="$PWD/fixture"
export TRAY_LINK_PREVIEW_LEGACY_DIR="$PWD/fixture/legacy"
build="$1"
shift
if [[ "${1:-}" == "add" && "${2:-}" == "__fixture_project__" ]]; then
  shift 2
  set -- add "$base/project" "$@"
fi

if [[ "$build" == "original" ]]; then
  exec node "$base/reference.cjs" "$@"
fi

# Verify the new row, then compare the catalog with the published CLI
# that predates T3 Code.
if [[ "${1:-} ${2:-} ${3:-}" == "config list ai" ]]; then
  output=$("$build" "$@")
  grep -Eq "'  T3 Code'.*'t3-code'.*'t3'" <<< "$output"
  grep -Fv "'  T3 Code'" <<< "$output"
  exit
fi

exec "$build" "$@"
BASH

binary=tlink-preview
if [[ -f "apps/cli-rust/target/debug/tlink-preview.exe" ]]; then
  binary=tlink-preview.exe
fi
binary="$root/apps/cli-rust/target/debug/$binary"

rust_anything() {
  npm exec --yes --package=rust-anything@5.1.1 -- rust-anything "$@"
}

cd "$scratch"
rust_anything app record . --name tlink --no-traps --fresh fixture \
  --normalize timestamps --normalize uuids --normalize 'position="position": [0-9]{13}' \
  --inputs "$root/verify/cli-project-cases.jsonl" -- bash "$scratch/run.sh" original
rust_anything app replay . --build "bash \"$scratch/run.sh\" \"$binary\""
