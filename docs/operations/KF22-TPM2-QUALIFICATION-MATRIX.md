# KF22 TPM 2.0 Qualification Matrix

| ID | Requirement | Test/evidence | State |
|---|---|---|---|
| K22-001 | Feature is opt-in and gated | Cargo feature/source guard | Source checked |
| K22-002 | Evidence input is canonical JSON | Unit test | Authored; not executed here |
| K22-003 | Unknown fields rejected | Serde `deny_unknown_fields` | Source checked |
| K22-004 | Evidence and components are bounded | Contract and decoder checks | Source checked |
| K22-005 | AK must exist in signed manifest | Unit test | Authored; not executed here |
| K22-006 | AK manifest must use enforcing dedicated role | Unit test | Authored; not executed here |
| K22-007 | AK manifest epoch floor enforced | Constructor validation | Source checked |
| K22-008 | AK revocation is enforced | Request-time validation | Source checked |
| K22-009 | Hardware flag requires EK + ActivateCredential enrollment evidence | Manifest shape validation | Source checked; independent evidence issuance still required |
| K22-010 | Software/unverified AK cannot claim hardware provenance | Unit and swtpm tests | Authored; not executed here |
| K22-011 | PCR manifest requires enforcing dedicated role | Constructor validation | Source checked |
| K22-012 | PCR manifest epoch floor and TTL enforced | Constructor validation | Source checked |
| K22-013 | Exact PCR snapshot digest must be allowlisted | Unit/integration test | Authored; not executed here |
| K22-014 | Quote qualifier binds nonce | Qualifier unit test and live replay test | Authored; not executed here |
| K22-015 | Quote qualifier binds node and identity epoch | Qualifier unit test | Authored; not executed here |
| K22-016 | Quote qualifier binds serving key | Qualifier unit test | Authored; not executed here |
| K22-017 | AK identity matches existing KF19 pinned host identity | Unit test | Authored; not executed here |
| K22-018 | Quote signature/qualifier/PCR are checked by TPM tool | `tpm2_checkquote` | Requires tpm2-tools/TPM or swtpm |
| K22-019 | Verifier executable path and digest pinned | Unit/source guard | Source checked |
| K22-020 | Tool replacement after construction denied | Regression test | Authored; not executed here |
| K22-021 | Tool process uses fixed args, no shell and cleared env | Source guard | Source checked |
| K22-022 | Tool child has monotonic timeout and kill | Source guard/unit test | Source checked; runtime not executed |
| K22-023 | Evidence temp directory is private and cleaned | Source review | Source checked |
| K22-024 | Verifier binary digest recorded in signed provenance | Claim/unit assertion | Authored; not executed here |
| K22-025 | AK and PCR policy epochs recorded in signed provenance | Claim/unit assertion | Authored; not executed here |
| K22-026 | Python qualifier output equals Rust encoding | Cross-language parity guard | Source checked; helper run pending |
| K22-027 | Software TPM end-to-end quote path works | `scripts/kf22_tpm2_swtpm_qualification.sh` | Not executed in this environment |
| K22-028 | Hardware TPM path works | Approved hardware fleet | Not executed |
| K22-029 | EK certificate chain and ActivateCredential independently validated | Host-local chain/profile checks plus MakeCredential/ActivateCredential utility; independent enrollment-authority review | Python unit-tested; software-TPM execution pending; physical TPM and production manufacturer-root qualification required |
| K22-030 | TCG crypto-agile event log is mandatory in V2 evidence | V2 evidence contract and size guard | Source checked |
| K22-031 | TCG event log replays to selected quoted PCRs | `tpm2_checkquote -e` plus swtpm fixture | Authored; not executed in this environment |
| K22-032 | Event-log and PCR-snapshot digests are committed into signed runtime measurement | Domain-separated composite digest | Source checked |
| K22-033 | Event-level RIM appraisal against approved firmware/software components | TCG PC Client RIM/reference-value appraisal | Not implemented |
| K22-034 | Durable manifest epoch anti-rollback authority | Deployment policy store integration | External integration required |
| K22-035 | KMS/HSM provider signing works in production | KF21 signer provider | External integration required |
| K22-036 | Multi-host admission/failover passes with TPM evidence | Integrated fleet tests | Not executed |
| K22-037 | Event logs larger than supported native bound are rejected | 60 KiB input cap | Source checked |
| K22-038 | Tampered event-log PCR extension is rejected | swtpm harness appends a mismatching PCR0 EV_ACTION digest and expects `tpm2_checkquote -e` failure | Authored; not executed in this environment |
| K22-039 | Directly measurable EventData digests fail closed for supported event classes | KELSON parser validates EV_S_CRTM_VERSION, EV_SEPARATOR, EV_EFI_VARIABLE_DRIVER_CONFIG, and EV_EFI_GPT_EVENT before native replay, enforcing their TCG PCR placement; caller-defined EV_IPL is restricted away from the firmware PCRs and remains unappraised pending a signed loader-specific profile | Source/unit tests implemented; runtime qualification pending; RIM appraisal still open for unappraised events |
| K22-040 | EK certificate chain validates to separately approved manufacturer roots | OpenSSL strict X.509 path validation using offline root bundle and review reference | Unit-tested with generated test CA; production manufacturer roots pending |
| K22-041 | EK certificate complies with required v2.7 profile subset | Critical BasicConstraints/KeyUsage, TPM directoryName SAN attributes, AKI, optional TCG EK EKU and bounded RSA/ECC profiles | Unit-tested; manufacturer certificate interoperability pending |
| K22-042 | EK certificate SPKI matches the TPM EK object | DER SubjectPublicKeyInfo equality between certificate and `tpm2_readpublic` output | Unit-tested; live TPM execution pending |
| K22-043 | AK public key and TPM Name are read from the enrolled TPM | `tpm2_readpublic` for AK context; SHA-256 TPM Name required | Unit-tested with shim; live TPM execution pending |
| K22-044 | ActivateCredential proves EK/AK same-TPM association | MakeCredential uses the exact 32-byte one-time control-plane challenge nonce, bound to EK public key and AK Name; ActivateCredential output is compared constant-time and its digest is correlated with the signed challenge issuance record | Unit-tested with shim; swtpm and physical TPM execution pending |
| K22-045 | Test TPM cannot be promoted as hardware-backed | Explicit software-test class always emits hardware_backed=false; production class requires reviewed root approval reference | Unit-tested; live swtpm qualification pending |
| K22-046 | Tool supply-chain inputs are pinned | Absolute regular paths, non-symlink, permission checks, SHA-256 before and after every execution, deadlines | Unit-tested; production package pinning pending |
| K22-047 | Enrollment report protects secrets and audit fields | 0600 atomic output, secret/credential blobs excluded, domain-separated activation record digest | Unit-tested |
| K22-048 | Real TPM command sequence works in CI software TPM | Isolated swtpm test generates test EK chain and executes readpublic/MakeCredential/ActivateCredential | Authored; not executed in this environment |
| K22-049 | Pinned TPM/OpenSSL utility replacement is rejected | Replace a configured tool after recording its SHA-256 and require enrollment to fail before invocation | Unit-tested; run on CI |
| K22-050 | Enrollment unit tests execute in CI | Python cryptography-backed certificate fixtures and negative-path tests | CI configured; remote run pending |
| K22-051 | Crypto-agile SHA-1/256/384/512 bank parser behavior | Multi-bank direct-payload event-log unit test | Authored; Rust execution pending |
| K22-052 | EK profile rejects missing AKI and noncritical mandatory extensions | Generated EK certificate negative-path tests | Python unit-tested |

## Acceptance rule

K22-001 through K22-027 are source/unit/integration qualification targets. Production hardware-root-of-trust acceptance additionally requires K22-028, K22-029, K22-034, K22-035 and K22-036. A claim of end-to-end measured-boot integrity additionally requires K22-031 and K22-033; K22-030 and K22-032 are baseline source contracts. K22-037 is a safe rejection bound, not a statement that TCG event logs are limited to 60 KiB. K22-038 must pass in the executable swtpm qualification before production acceptance. K22-039 is source-implemented for the explicitly supported direct-payload event classes, but runtime qualification is pending and unappraised events still require RIM/reference appraisal. K22-040 through K22-052 add EK/ActivateCredential enrollment, certificate-profile negative cases, pinned-tool integrity, CI and supported multi-bank parser coverage. Software-TPM success is never an alternative to hardware qualification.
