#!/bin/sh
# dev-only: local/CI test role provisioning; production MUST supply secrets out-of-band.
set -eu

psql -v ON_ERROR_STOP=1 \
  --username "$POSTGRES_USER" \
  --dbname "$POSTGRES_DB" \
  -v owner_password="${EGHIL_OWNER_PASSWORD:-dev_owner_pw}" \
  -v platform_password="${EGHIL_PLATFORM_PASSWORD:-dev_platform_pw}" \
  -v report_password="${EGHIL_REPORT_PASSWORD:-dev_report_pw}" \
  -v trust_verifier_password="${EGHIL_TRUST_VERIFIER_PASSWORD:-dev_trust_verifier_pw}" \
  -v key_agent_password="${EGHIL_KEY_AGENT_PASSWORD:-dev_key_agent_pw}" \
  -f /etc/eghil/roles.sql

