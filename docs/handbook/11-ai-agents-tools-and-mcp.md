# 11. AI agents, tools and MCP

## 11.1 AI is an optional capability surface

The public `eghil` facade makes AI exports conditional on the `experimental-ai` feature. The relevant granular packages are:

- `platform/eghil-client` — `AiClient` port and deterministic stub provider;
- `platform/eghil-tools` — tool contracts binding names to operations and capability metadata;
- `platform/eghil-agents` — agent runtime contract;
- `platform/eghil-mcp` — MCP surface and tool-manifest generation.

`crates/platform-services` also contains AI/MCP runtime-host service abstractions. These packages do not mean a production model provider, vector database, hosted agent orchestration service or MCP server has been configured. A live provider is an adapter behind the client port and must be separately configured and qualified.

## 11.2 Tool calls should reuse normal operations

A tool is not a privileged back door into the database. A tool definition should name a stable domain operation and declare the capability, input schema, output schema, data classification and timeout/rate limits required for that operation.

The documented source direction is:

```mermaid
flowchart LR
  AGENT[Agent] --> TOOL[ToolSpec / tool manifest]
  TOOL --> OP[Command or Query operation]
  OP --> ENGINE[Execution engine]
  ENGINE --> AUTH[Same principal / scope / policy checks]
  AUTH --> HANDLER[Domain handler]
  HANDLER --> RESULT[Constrained result]
```

The `eghil-agents` package description explicitly states that agents run under the caller's principal and that capability, scope and policy apply unchanged. The MCP package description states that MCP calls enter the same ToolSpec → operation → Engine path. Preserve that design.

## 11.3 Identity and context propagation

An agent run should receive a bounded execution context tied to the authenticated caller (or a separately authenticated service principal). The model must not be allowed to choose a principal, tenant, role, policy revision or tool permission by emitting JSON. Those values are host-derived.

Delegation is valid only when the platform issues a constrained grant. If an agent acts on behalf of a user, record both the initiating principal and the delegated agent identity. The effective capability set must be the intersection of the caller's allowed actions and the delegation grant—not a union that increases authority.

## 11.4 Tool safety requirements

- Use typed/strict schemas and reject unknown or out-of-range fields.
- Treat model output as untrusted input, including tool names and IDs.
- Avoid unconstrained SQL, shell, filesystem, arbitrary URL or arbitrary code tools.
- Apply SSRF protections to any outbound fetch connector.
- Enforce capability, tenant, scope, ownership and resource authorization on the backend operation.
- Bound request and response bytes, tool duration, model tokens, retries and concurrent calls.
- Redact secrets and sensitive records from prompts, logs and tool results.
- Require approval/dual control for sensitive financial, destructive, identity or infrastructure actions.
- Use idempotency keys for state-changing operations and return a durable operation ID.
- Audit tool name/version, user/agent identity, decision, operation and result category without storing unnecessary prompt secrets.

## 11.5 MCP security model

An MCP server should expose a curated tool catalog, not automatically export every application function. Each tool should have a reviewed public name, input/output contract, capability binding, tenant/resource rules, rate limits and audit classification. The MCP transport authenticates the remote client, but each operation still rechecks the application authorization context.

## 11.6 Provider and retrieval boundaries

External AI/model providers can receive prompt content outside the application's trust boundary. Before enabling one, decide:

- which data classifications may leave the system;
- whether requests are retained or used for provider training;
- region/jurisdiction and contractual controls;
- private network/egress policy;
- encryption in transit and secret handling;
- timeout, rate, quota and cost ceilings;
- fallback behavior and model version pinning;
- output validation and prompt-injection defenses.

Retrieval/search/vector results must be filtered by the same tenant and permission model before content is sent to a model. A vector similarity hit is not authorization.

## 11.7 Current maturity

The source defines contracts and deterministic stubs. The feature is marked `experimental-ai` at the public facade. Treat live provider connectivity, agent reliability, memory, evaluation, tool sandboxing and MCP network exposure as deployment-specific until their concrete adapters and tests are inspected. Do not describe the AI feature surface as generally production-ready based solely on the package names or contracts.
