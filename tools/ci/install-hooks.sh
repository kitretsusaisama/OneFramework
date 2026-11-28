#!/usr/bin/env bash
# Install local git pre-commit hook for repo integrity and secret scanning.
# Run once per clone; P1 wires the underlying scripts into CI `docs-scripts`.
set -euo pipefail

REPO_ROOT="$(git rev-parse --show-toplevel)"
mkdir -p "$REPO_ROOT/.git/hooks"

cat > "$REPO_ROOT/.git/hooks/pre-commit" <<'HOOK'
#!/usr/bin/env bash
set -euo pipefail
bash tools/ci/repo-integrity.sh && bash tools/ci/secret-scan.sh --staged
HOOK

chmod +x "$REPO_ROOT/.git/hooks/pre-commit"
echo "install-hooks: installed .git/hooks/pre-commit"

