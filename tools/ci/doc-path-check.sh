#!/usr/bin/env bash
# Governance & root doc path checker + retracted-phrase guard (GOV-05 / GOV-08 / MNC-P0-6 / MNC-P0-9).
set -euo pipefail

REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

DOCS=(
  "GOVERNANCE.md"
  "CONTRIBUTING.md"
  "ARCHITECTURE.md"
  "SECURITY.md"
  "COMPATIBILITY.md"
  "DEPENDENCY-POLICY.md"
)

missing=0
for doc in "${DOCS[@]}"; do
  [[ -f "$doc" ]] || continue
  while IFS=: read -r lineno line; do
    while IFS= read -r token; do
      p="${token#\`}"
      p="${p%\`}"
      p="${p%%:*}"
      p="${p%%#*}"
      case "$p" in
        http://*|https://*|*"<"*|*"{"*|*"*"*|target/*|.git/*|*/...|*...*) continue ;;
        platform/*|adapters/*|tooling/*|conformance/*|specs/*|docs/*|database/*|config/*|tools/*|examples/*|framework/*|automation/*|install/*|resources/*|routes/*|validation/*)
          [[ "$p" == *" "* ]] && continue
          [[ "$p" == *"::"* ]] && continue
          check_p="${p%/}"
          if [[ ! -e "$check_p" ]]; then
            echo "doc-path-check [FAIL]: $doc:$lineno references missing path '$p'" >&2
            missing=$((missing + 1))
          fi
          ;;
      esac
    done < <(printf '%s\n' "$line" | grep -oE '`[A-Za-z0-9_./*-]+`' || true)
  done < <(grep -n '`' "$doc" || true)
done

# MNC-P0-9: retracted-phrase guard over root docs
retracted_hits=0
ROOT_ARCH_DOCS=(
  "GOVERNANCE.md"
  "ARCHITECTURE.md"
  "KELSON_DOMAIN_DRIVEN_ENTERPRISE_PLATFORM_ARCHITECTURE.md"
  "KELSON_ENTERPRISE_ARCHITECTURE_AND_ASSURANCE_PLAN.md"
  "KELSON_FRAMEWORK_PRODUCT_DISTRIBUTION_RFC_001.md"
)
for doc in "${ROOT_ARCH_DOCS[@]}"; do
  [[ -f "$doc" ]] || continue
  if grep -nE 'machine-enforced in CI via `validation/architecture`' "$doc" >/dev/null 2>&1; then
    echo "doc-path-check [FAIL]: retracted phantom path claim found in $doc" >&2
    retracted_hits=$((retracted_hits + 1))
  fi
done

if [[ "$missing" -gt 0 || "$retracted_hits" -gt 0 ]]; then
  echo "doc-path-check: FAILED (missing=$missing, retracted=$retracted_hits)" >&2
  exit 1
fi

echo "doc-path-check: OK (${#DOCS[@]} governance/root docs checked, 0 dangling paths)"
