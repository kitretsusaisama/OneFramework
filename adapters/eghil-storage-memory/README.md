# `eghil.storage.memory`

A process-local, volatile reference adapter used for managed-runtime wiring and
provider-independent contract tests. It is **not** a durable storage provider
and must not be used as production persistence or shared across tenant scopes.

The adapter intentionally uses the `eghil.storage.memory` v2 manifest. Do not
reuse `eghil.storage.local`: that adapter declares persistent durability and has
a different failure, recovery and lifecycle contract.
