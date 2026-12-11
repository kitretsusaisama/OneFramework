# `keel.storage.memory`

A process-local, volatile reference adapter used for managed-runtime wiring and
provider-independent contract tests. It is **not** a durable storage provider
and must not be used as production persistence or shared across tenant scopes.

The adapter intentionally uses the `keel.storage.memory` v2 manifest. Do not
reuse `keel.storage.local`: that adapter declares persistent durability and has
a different failure, recovery and lifecycle contract.
