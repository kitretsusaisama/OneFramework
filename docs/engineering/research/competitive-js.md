---
doc_id: KELSON-GOV-012
title: "Competitive Research: JavaScript and TypeScript Ecosystem"
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - product

classification: internal

created: 2026-12-09
updated: 2026-12-09

source_commit: dfddd20534ac30f571a14196a54778ad71324adc

related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence:
  - docs/engineering/research/competitive-js.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---
# Competitive Research: JavaScript and TypeScript Ecosystem

This document surveys five JavaScript/TypeScript server frameworks as competitive input for KELSON, a Rust application
framework. Every version number, license and engine floor below was read from the package's own registry metadata on
`registry.npmjs.org` (`/<pkg>/latest`) on 2026-12-09, not from a blog or memory. Behaviour claims are cited to the
vendor's own documentation, and where a vendor makes a comparative claim about a *different* vendor (NestJS's benchmark
table, AdonisJS's "vs. NestJS" paragraph), that is labelled as a vendor claim rather than an independent finding.

Two dimensions in this brief are only partly answerable from public sources and are flagged throughout:
**"documented time from install to working app"** â€” no vendor publishes a measured onboarding latency, only a command
sequence â€” and **throughput/bundle-size comparisons** â€” the only cross-framework numbers found are vendor-authored.

## Summary table

| Framework | Version (2026-12-09) | Licence | Strength | Limitation |
|---|---|---|---|---|
| NestJS | `@nestjs/core` 12.6.3 | MIT | Only framework here with a real module + DI architecture and a first-party package per backend need (auth, authz, queues, outbox, idempotency, workflows, health) | Runtime DI driven by decorators and emitted reflection metadata; interfaces cannot be injection tokens; heaviest abstraction cost per request path; pinned to `rxjs` and `reflect-metadata` peers |
| AdonisJS | `@adonisjs/core` 7.7.2 | MIT | Most complete "batteries included" backend: Lucid ORM, migrations, factories, auth guards, Bouncer policies, health checks, queues, Japa testing, all versioned together | Requires Node.js >= 24 and ESM; decorator semantics (`experimentalDecorators` + `emitDecoratorMetadata`) for DI; queues and OTel integration still documented as experimental |
| Fastify | `fastify` 5.12.8 | MIT | Smallest contract surface with the strongest *composition* primitive: plugin encapsulation as a DAG with per-scope hooks, compiled JSON-Schema validation and fast response serialization | No DI container, no ORM, no queue, no auth in core â€” everything beyond routing is a plugin you select; documented policy allows breaking changes in *minor* releases for security |
| Hono | `hono` 5.0.0 | MIT | Web-Standards core that runs unchanged on Node, Workers, Deno, Bun and Lambda; excellent typed client (`hc`) inferred from routes; very small install footprint | ESM-only and Node >= 22.12; no ORM, queue, or DI; v5 removed the bundled runtime adapters into `@hono/*`; v4 is security-fix-only until end of April 2027 |
| Next.js | `next` 16.5.1 | MIT | The only framework here that is primarily a UI runtime with a server side: file-system routing, RSC boundaries, Route Handlers, first-class codemods | Not a backend framework: no ORM, no queue, no auth, no DI; `app/` conventions constrain structure; enormous install (19,852,805 bytes unpacked, 9,220 files) with per-platform SWC binaries |

All five are MIT. None of them is a "framework" in the same sense: NestJS and AdonisJS are *application architectures*;
Fastify and Hono are *HTTP cores and composition primitives*; Next.js is a *rendering runtime*. The useful comparison for
KELSON is therefore not "which is fastest" but "which layer of the stack does each own, and what does it make the
application author write by hand".

## NestJS

### Onboarding and project architecture

**Onboarding.** Documented path is two commands: `npm i -g @nestjs/cli` then `nest new project-name`. The CLI asks which
module system to use â€” **ESM is the default and pairs with Vitest as the test runner; CommonJS pairs with Jest** â€” then
offers NestJS Observe and the official agent skills. Generated projects have TypeScript `strict` enabled. Documented
runtime floor is **Node v20.19+ (or v22.12+ on the 22.x line)**; the *generators* (`nest new`, `nest generate`,
`nest upgrade`) additionally require v22.22.3+, v24.15+ or v26+.

```text
src/
  app.controller.ts       # one route
  app.controller.spec.ts  # unit test for it
  app.module.ts           # root module
  app.service.ts          # one service
  main.ts                 # NestFactory bootstrap
```

**Architecture.** The unit of composition is the **module**: a class decorated with `@Module({ imports, controllers,
providers, exports })`. The CLI convention is one directory per module. Modules can be *dynamic* (a factory returning a
module, used to parameterise a package at import time) and *lazy* (loaded on demand via the router or a `ModuleRef`).
An application can also be collapsed to a single file via `nest new --minimal`, or the root module class can be dropped
entirely and its metadata object passed straight to `NestFactory.create()`.

**Onboarding time.** No measured figure is published. The documented sequence is: 2 shell commands, 3 CLI prompts, and a
`npm run start:dev` to a `Hello World!` on port 3000. **UNVERIFIED (measured)**: an actual install-to-first-response time
would have to come from a first-party study or a reproducible benchmark (e.g. a CI job timing `nest new` through first
200 response); the docs site does not publish one.

### HTTP pipeline and security

**Routing and controllers.** `@Controller('cats')` plus method decorators (`@Get()`, `@Post()`) build the route table;
`@Param`, `@Query`, `@Body`, `@Headers` bind request parts. Handlers return the response body directly.

**The pipeline is five distinct, ordered enhancer kinds**, which is the single most transferable idea in NestJS:

| Stage | Primitive | Purpose |
|---|---|---|
| 1 | Middleware | Express/Fastify-style, runs before the route is known |
| 2 | Guards | `CanActivate` â€” yes/no authorization decision before the handler |
| 3 | Pipes | Transform and validate arguments (`ValidationPipe`, `ParseIntPipe`, `ParseUUIDPipe`) |
| 4 | Handler | Controller method |
| 5 | Interceptors | Wrap the handler, can transform the returned value or stream |
| â€” | Exception filters | Catch anything thrown above; `HttpException` carries status |

**Platform.** Nest does not talk to an HTTP server directly. Three adapters ship: `@nestjs/platform-express` (the
default), `@nestjs/platform-fastify`, and `@nestjs/platform-node` on `node:http` â€” the last is *recommended from v12.3*
and slated to be the default in v13. The application object's type is inferred from the adapter instance passed to
`NestFactory.create()` since v12.6, which is what makes adapter-specific methods type-check.

**Validation.** Two strategies coexist, and they can run simultaneously:
`ValidationPipe` validates a **decorated DTO class** with `class-validator` + `class-transformer`;
`StandardSchemaValidationPipe` validates a **schema object** from Zod, Valibot, ArkType or anything else implementing
[Standard Schema](https://standardschema.dev/), declared inline as `@Body({ schema })`. The documented runtime limits of
the class-based path are the important part: *"TypeScript does not emit metadata for generics or interfaces, so
`ValidationPipe` cannot validate DTOs declared with them"* and DTOs must not be imported with `import type` because the
import is erased. `ValidationPipe` defaults the trim/coerce behaviour (`transform`, `whitelist`, `forbidNonWhitelisted`)
to off, so an application that forgets to configure it accepts unknown properties.

**Security.** Documented modules: `@nestjs/authentication` (bearer/JWT, `@Public()`, `@Authenticate({ optional: true })`),
`@nestjs/authorization` (policies + `@Can()`), Helmet headers, CORS, CSRF, `@nestjs/throttler` for rate limiting, and
encryption/hashing. The authorization design is notably strict: `AuthorizationGuard` is global and **denies by default** â€”
a handler with no `@Can()`, no `@Can.Anyone()` and no `@Public()` is closed, and the module logs every such handler at
startup. Denials map to 401 for guests and 403 for signed-in users, and `authorize()` throws a non-HTTP
`AuthorizationError` so the same check works in queue workers and WebSocket gateways.

### Data

Nest is explicitly **database-agnostic** and ships no ORM of its own. First-party integration packages exist for
TypeORM (`@nestjs/typeorm`), Drizzle (`@nestjs/drizzle`), Sequelize (`@nestjs/sequelize`) and Mongoose
(`@nestjs/mongoose`), with Prisma and MikroORM covered by documentation chapters rather than a wrapper package.
Consequences for a framework author: **migrations, seeding, transactions and the query builder are entirely the ORM's
responsibility**, and Nest contributes only (a) a module that opens the connection and (b) a provider that hands out the
handle. The `forRootAsync({ useFactory, inject })` pattern is the standard way to build a connection from config
providers, which is where runtime DI earns its keep.

**UNVERIFIED (absent-feature claim):** no first-party seeding or migration runner appears in the `llms.txt` index; the
confirming source would be `docs.nestjs.com/data/overview.md` plus each integration package's README, checked for a
`seed`/`migrate` provider.

### Background work, operations, enterprise

This is where NestJS is furthest ahead of the rest and where the list is entirely first-party:

| Need | Package (per docs index) |
|---|---|
| Queues | `@nestjs/bullmq` |
| Scheduling | `@nestjs/schedule` |
| Single-instance execution of a scheduled job | `@nestjs/locks` |
| Retries, timeouts, circuit breakers | `@nestjs/resilience` |
| Idempotency keys | `@nestjs/idempotency` |
| Transactional outbox | `@nestjs/outbox` |
| Long-running, restart-surviving processes | `@nestjs/workflows` |
| Health/readiness | `@nestjs/terminus` |

**Operations.** A built-in `Logger` is the framework's own logging facade, and it is used by the framework itself, so
application logs and framework logs share one sink. For observability Nest now ships a *product*, **NestJS Observe**
(`@nestjs/observe`), wired into `NestFactory.create()` and reporting in terms of Nest's own building blocks (controllers,
providers, resolvers, queue consumers) rather than raw HTTP routes. It also documents an OpenTelemetry path and an
"choosing an APM" chapter. **This is a competitive signal for KELSON:** the vendor has concluded that framework-aware
tracing beats generic HTTP tracing, and monetises the difference.

**Enterprise.** Documented: a full multi-tenant SaaS tutorial (organizations, roles, invitations, tenant-scoped queries),
a commercial enterprise-support contract, and `AuthorizationEvents` for audit-style logging of denials. **UNVERIFIED
(absent-feature claim):** a first-party audit-log or data-governance module; the confirming source would be the
`docs.nestjs.com/llms.txt` index section "Security", which lists authentication, authorization, hashing, headers, CORS,
CSRF and rate limiting but no audit module.

### Testing, distribution, releases, extensibility

**Testing.** `@nestjs/testing` provides `Test.createTestingModule(metadata)` which boots a *real* DI graph in isolation,
then `moduleRef.get()` for static instances and `moduleRef.resolve()` for request-scoped ones. Overrides are first-class:
`overrideProvider`, `overrideGuard`, `overrideInterceptor`, `overrideFilter`, `overridePipe`, `overrideModule`. E2E uses
`createNestApplication()` plus Supertest against `app.getHttpServer()`, or `app.inject()` on the Node/Fastify adapters.
`useMocker()` auto-mocks every dependency a class declares â€” a direct consequence of having a runtime container that
knows the dependency graph. `CapturingLogger` asserts on log output. **Contract testing: UNVERIFIED** â€” no first-party
contract/pact support in the docs index.

**Distribution and releases.** Published as `@nestjs/*` on npm; `@nestjs/core` declares `"type": "module"` and
`engines.node >= 20`. Nest runs a **single major version number across `core`, `common`, `testing`, `platform-*`,
`microservices`, `websockets`, `cli` and `schematics`**, which is what makes one-command upgrades possible. Releases:
v8 (2021), v9 (2022), v10 (2023), v11 (2025), v12 (August 2026). Upgrade path is documented as **one major at a time**,
with per-step migration guides and archived docs for every major back to v4. `nest upgrade` exists for v11â†’v12 only and
"doesn't run on a project older than v11". **Semver policy as a written promise: UNVERIFIED** â€” the docs describe the
mechanics of majors and peer-dependency conflicts but no explicit semver guarantee document was found; the confirming
source would be the repository's `CONTRIBUTING.md` or a release-policy page on nestjs.com.

**Extensibility.** Modules (static, dynamic, lazy), a runtime DI container with four provider kinds (`useClass`,
`useValue`, `useFactory`, `useExisting`), custom decorators via `createParamDecorator`, `DiscoveryService` and
`ModuleRef` to reflect over the container at runtime, and lifecycle hooks (`onModuleInit`, `onApplicationBootstrap`,
`onModuleDestroy`, `beforeApplicationShutdown`, `onApplicationShutdown`).

### Build/runtime performance and edge

Nest publishes its own comparison (vendor-authored; reproduced in `docs.nestjs.com/faq/nest-vs-fastify-express-hono`),
`GET /` returning `Hello world!`, `wrk -t4 -c100`, Node.js 24.20, median of 3 rounds:

| Server | Requests/sec |
|---|---|
| Fastify | 57.1k |
| **Nest on Node adapter** | 55.6k |
| Hono on Node | 53.1k |
| Nest on Fastify | 52.6k |
| Express / Nest on Express | 37.0k |

A second round with a path parameter and a JSON body put Nest on Node within 3â€“6% of plain Fastify. Treat these as
Nest-authored and directionally useful only.

**TypeScript compile cost.** The docs recommend the SWC builder (`npm run start -- -b swc`) to speed up development
builds, and the hot-reload chapter states outright that *"TypeScript compilation has the biggest impact on your
application's bootstrapping time"*. **UNVERIFIED (magnitude):** no compile-time numbers are published; the confirming
source would be a measured `tsc` vs `swc` build on a reference application.

**Edge/serverless.** Nest is Node-centric. The FAQ entry for Cloudflare Workers summarises as *"Cloudflare Workers and
Nest solve different problems, and many systems use both"* â€” i.e. Workers is not the supported deployment target for the
full framework. Serverless is supported through a Lambda-oriented deployment chapter rather than a runtime-agnostic core.

## AdonisJS

### Onboarding and project architecture

**Onboarding.** `npm create adonisjs@latest [project-name]`, optionally with `--kit=hypermedia|react|vue|api|api-monorepo`.
The initializer is documented as downloading the starter kit, installing dependencies, creating `.env`, **generating a
fresh `APP_KEY`, and running the database migrations** â€” that is a materially longer automatic tail than Nest's. Then
`node ace serve --hmr`, and a working app at `http://localhost:3333`: the Hypermedia/Inertia kits render a welcome page,
**the API kit returns `{ "hello": "world" }`, and every kit already has working signup/login**. Requirements are
**Node.js >= 24 and npm >= 11**, with applications in ESM mode.

```text
app/{controllers,exceptions,mails,middleware,models,transformers,validators}
bin/{console.ts,server.ts,test.ts}
config/{app,auth,database,hash,limiter,logger,mail,session,shield,...}.ts
database/{migrations,seeders,factories,schema.ts,schema_rules.ts}
providers/app_provider.ts
start/{env.ts,kernel.ts,routes.ts}
tests/{unit,functional|browser}/ bootstrap.ts
ace.js  adonisrc.ts  vite.config.ts
```

`adonisrc.ts` is the project manifest: directory aliases, preload files, registered providers and commands, and "assembler
hooks" that run code at defined points in the lifecycle.

**Onboarding time.** Again no measured figure. What *is* documented and meaningful: the first command produces a
migrated database, a generated `APP_KEY`, and functioning authentication, so the distance from `create` to "sign in over
HTTP" is one command. **UNVERIFIED (measured)**: install-to-first-response wall-clock time.

### HTTP pipeline and security

**Routing.** Routes live in `start/routes.ts` (or `start/routes/*`) and bind to either closures or
`[controllers.Users, 'store']` â€” controllers are addressed through a **generated** `#generated/controllers` index rather
than a runtime scan. Route definitions support parameter matchers with `cast` functions, resource routes, route groups
with prefixes, and named routes used by the type-safe `urlFor()` helper. Middleware is declared in `start/kernel.ts` as
named server/router middleware, which is a *named pipeline* model rather than Nest's class-per-request pipeline.

**Errors.** A single global exception handler; `E_AUTHORIZATION_FAILURE` and friends are *self-handled* exceptions that
convert to plain text for HTML, an `errors` array for JSON, JSON:API `code`/`title` for `application/vnd.api+json`, and a
**redirect-back-with-flashed-input for HTML form submissions** when the session package is installed. That last
behaviour is a deliberate product decision (server-rendered apps first) that no other framework here matches.

**Security.** `@adonisjs/auth` provides guards (session, access tokens, basic auth, custom, social via Ally);
`@adonisjs/bouncer` provides abilities and policies; `@adonisjs/shield` provides CSRF and security headers;
`@adonisjs/cors`, `@adonisjs/limiter` (with weighted rate limiting and a `limit:exceeded` event), `@adonisjs/encryption`
(algorithm-selectable drivers in v7, with a `legacy` driver for migrating v6 data), and `@adonisjs/hash`. Environment
variables are validated through `start/env.ts` with a declarative schema, so a missing secret fails at boot â€” the pattern
Nest's own authorization tutorial has to recommend manually via `@nestjs/config`.

**Bouncer in detail** (the closest analogue to Nest's policies, and a useful contrast): abilities are `Bouncer.ability()`
functions; policies are `BasePolicy` subclasses with one method per action; `bouncer.allows/denies/authorize/execute`
return a boolean, throw, or return an `AuthorizationResponse` carrying `message` and `status` so a denial can be a **404
rather than a 403** to hide resource existence; `before`/`after` hooks give policy-wide overrides; `allowGuest` /
`@allowGuest` opt a check into running for anonymous users. Policies are resolved through the IoC container, so they can
be constructor-injected.

### Data

AdonisJS is the only framework surveyed with a **first-party ORM** and a coherent data story:

- **Lucid**, an Active Record ORM built on Knex, supporting MySQL, PostgreSQL, Turso, SQLite and MSSQL.
- **Migrations-first schema generation**: after `migration:run`, Lucid scans the database and generates
  `database/schema.ts` containing typed schema classes (`PostSchema` with `@column()` declarations, `$columns` tuples,
  snake_caseâ†’camelCase mapping, `| null` unions, Luxon `DateTime`). Models extend the generated class. The docs are
  emphatic that generated files must never be edited, because they are regenerated.
- **Transactions**: `db.transaction(async (trx) => ...)` with `model.useTransaction(trx)`, plus manual control,
  isolation levels and savepoints documented separately in the Lucid docs.
- **Seeding and factories**: `database/seeders` and `database/factories`, with `Factory.define(Model, ({ faker }) => ...)
  .build()`, `.createMany(n)`, `.merge({...})`, `.apply('published')`.
- **Schema dumping**: `node ace schema:dump` squashes hundreds of migrations into one SQL file.
- **Query builder**: `db.from(...)`/`db.insertQuery()` work exactly like Knex, and `Model.query()` returns model
  instances. Documented trap: direct query-builder updates bypass model hooks and timestamp updating.

This is the single largest capability gap between AdonisJS and Fastify/Hono, and the thing a Rust framework should study
most closely: the ORM is not bolted on, it shares the migration runner, the CLI, the generator and the type system with
the framework.

### Background work, operations, enterprise

**Background work.** `@adonisjs/queue` â€” documented, but **explicitly marked experimental**: *"Its API may change between
minor releases until it reaches a stable version. Pin the package version."* What it documents is nonetheless the most
complete queue design of any framework here: Redis / Database / Sync adapters; job classes with typed payloads and a
`static options` block (`maxRetries`, `retry`, `priority`, `timeout`, `failOnTimeout`, `removeOnComplete`,
`removeOnFail`); exponential / linear / fixed / custom backoff with jitter; **dispatch-time deduplication** with
`added | skipped | replaced | extended` outcomes; batching via `dispatchMany`; cron and interval schedules with IANA
timezones, `from`/`to`/`limit`; a worker with concurrency, stalled-job detection (`stalledThreshold`,
`maxStalledCount`), heartbeats that renew ownership, `unknownJobRetries` for rolling deploys, and graceful shutdown that
stops picking up work and drains; `queue:migrate` for storage upgrades; experimental OTel instrumentation producing
producer and consumer spans; and a `QueueManager.fake()` test adapter with `assertPushed`/`assertNotPushed`/
`assertPushedCount`. The documented caveat matters: **deduplication only applies to Redis and Database adapters, and not
to batch or scheduled dispatch** â€” uniqueness for those must be enforced by the application.

**Operations.** Health checks are in core: `node ace configure health_checks` generates liveness (`/health/live`, always
200) and readiness (`/health/ready`, runs registered checks and returns 503 on failure) endpoints, with built-in
`DiskSpaceCheck`, `MemoryHeapCheck`, `MemoryRSSCheck`, `DbCheck`, `DbConnectionCountCheck`, `RedisCheck`,
`RedisMemoryUsageCheck`, threshold customisation, `.cacheFor('1 hour')` result caching, custom `BaseCheck` subclasses,
and a `adonisjs.health.check` diagnostics tracing channel. Logging is Pino-based (`@adonisjs/logger`), and
`@adonisjs/otel` provides OpenTelemetry.

**Enterprise.** Multi-tenancy is claimed at the positioning level (*"Build multi-tenant applications without relying on
third-party services"*) but is not a framework primitive â€” there is no tenant-scoped data layer. **UNVERIFIED (absent
feature):** first-party audit logging or permission governance beyond Bouncer; the confirming source would be the
`adonisjs.com/packages` listing.

### Testing, distribution, releases, extensibility

**Testing.** AdonisJS uses **Japa**, a runner the maintainers built and own, and the docs say so bluntly: *"Having seen
the community shift from Mocha to Jest to Vitest, we're glad we invested in tooling we control."* Suites are declared in
`adonisrc.ts` (`unit`, `browser` in the Hypermedia/Inertia kits; `unit` + `functional` in the folder-structure page) with
per-suite timeouts; `tests/bootstrap.ts` configures plugins and lifecycle hooks; `configureSuite` starts an HTTP server
only for suites that need one; `.env.test` is loaded automatically and overrides `.env`; `node ace test --bail`,
`--failed`, `--watch`, `--tests`, `--files`, `--groups`, `--tags`, and `--shard=1/4` for splitting across CI jobs.
Database assertions and test doubles are first-party packages. **Contract testing: UNVERIFIED** â€” none documented.

**Distribution.** `@adonisjs/*` on npm plus `create-adonisjs`; every package on the documented ecosystem page is
maintained by the core team, and the introduction states *"All documentation, tooling, and packages follow semantic
versioning."*

**Releases.** The releases page is a running changelog of security and feature releases across ~30 packages, including
explicit security entries: *"Fix a denial of service through multipart field names"* (bodyparser 10.1.7 / 11.1.1),
*"Fix OAuth state check bypass"* (ally 5.1.2 / 6.3.1), *"Security fix for ReDoS in the slug route matcher"*
(http-server 9.1.1), *"Security fix: open redirect in `response.redirect().back()`"*. Note the pattern: **the same fix is
released on multiple maintained majors in parallel** (10.x and 11.x of bodyparser), which is real evidence of a
backporting policy even without a written LTS document. Upgrade tooling: the v6â†’v7 guide ships a **copy-paste prompt for
a coding agent** that performs the mechanical steps (package bump, `ts-node`â†’`@poppinss/ts-exec`, hook renames, glob
syntax, encryption config split, helper removals), i.e. the "codemod" is delivered as agent instructions rather than a
binary. `@adonisjs/core` does export an `./ace/codemods` entry point, so programmatic codemods also exist.

**Extensibility.** Service providers (`providers/*.ts`, registered in `adonisrc.ts`, with `boot`/`ready`/`start`/`shutdown`
lifecycle) are the composition unit; the container (`@adonisjs/fold`) provides bindings, singletons, and â€” since fold
11.1.0 â€” **conditional bindings**; macros and getters extend framework classes at runtime with TypeScript declaration
merging; assembler hooks (`fileChanged`, `devServerStarted`, `buildStarting`, `buildFinished`, `fileAdded`, `fileRemoved`,
`testsStarting`, `testsFinished`) let a package run code inside the dev/build lifecycle; and dedicated extension APIs
exist for hash drivers, session stores, social-auth drivers, i18n loaders/formatters and REPL methods.

### Build/runtime performance and edge

AdonisJS has no vendor-published throughput table of its own. Two indirect data points: NestJS's benchmark reproduction
notes that it *includes servers for Hono, Koa, Elysia and AdonisJS*, so comparable numbers exist but are **UNVERIFIED**
in this document (the confirming source is `github.com/nestjs/nest` PR #18063's reproduction scripts, run locally). The
release notes do document performance work in progress: *"Faster route matching"* (http-server 9.3.1), *"Faster container
resolution"* (fold 11.1.1), *"Faster Ace CLI startup with targeted imports"* (core 7.5.1), *"Make serialization up to 5x
faster for nested resources"* (http-transformers 2.3.2), *"Linear-time path decoding"* (http-server 9.3.2).

**Edge/serverless.** AdonisJS targets long-running Node processes (HMR dev server, `node ace serve`, process managers);
the deployment chapter covers traditional hosting. No Workers/edge runtime support is documented. **UNVERIFIED (absent
feature)**; confirming source would be the `deployment` guide.

## Fastify

### Onboarding and project architecture

`npm i fastify`, then roughly a dozen lines to a listening server. There is no framework-controlled project structure:
Fastify is a library you compose. **UNVERIFIED (absence claim):** that Fastify ships no official project generator in
the core repo; the confirming source is the `fastify-cli` package (`github.com/fastify/fastify-cli`), which exists as a
separate project.

**The composition model is the important part, and it is not DI.** `register()` creates a **new scope**: decorations
added inside do not leak to ancestors, only to descendants. The docs describe the resulting structure as *"a directed
acyclic graph (DAG) â€¦ avoiding cross-dependency issues"*. Two escape hatches break encapsulation deliberately:
`fastify-plugin` (the recommended way â€” it also lets a plugin declare the Fastify version range it supports) and the
`'skip-override'` symbol (documented but discouraged). Plugin options carry Fastify-specific keys
(`logLevel`, `logSerializers`, `prefix`) that are *ignored* when the plugin is wrapped by `fastify-plugin`, and `prefix`
stops working on wrapped routes â€” a real sharp edge.

So: NestJS provides a container that resolves a graph; Fastify provides a **tree of scopes with ordered registration**.
Both produce a DAG, but Fastify's is built by *lexical position in the file*, and there is no `inject` keyword â€” a plugin
receives the instance and decorates it.

### HTTP pipeline and security

**Hooks are the pipeline**, and there are ten request/reply hooks plus six application hooks, all encapsulated except
`onClose`, all available per-route:

```text
onRequest â†’ preParsing â†’ preValidation â†’ preHandler â†’ handler
          â†’ preSerialization â†’ onSend â†’ onResponse
          (onError, onTimeout, onRequestAbort as needed)
onReady Â· onListen Â· preClose Â· onClose Â· onRoute Â· onRegister
```

Two documented subtleties are worth copying into any framework design review: responding from a hook *stops the chain*,
but an `async` hook must **`return reply`** (a bare `reply.send()` lets the hook settle on the next microtask tick while
`onSend` is still running, so the request "appears to work and then stops working when an unrelated hook is added
elsewhere"); and callback vs `async` must never be mixed, or the chain runs twice.

**Validation and serialization** are the differentiator. Route schemas (`body`, `querystring`/`query`, `params`,
`headers`, and per-`content`-type bodies) are compiled with **Ajv v8**, and response schemas are compiled with
**fast-json-stringify**, which the docs say *"can drastically increase throughput and help prevent accidental disclosure
of sensitive information"*. The documented baseline Ajv configuration is security-relevant:

```js
{ coerceTypes: 'array', useDefaults: true, removeAdditional: true,
  uriResolver: require('fast-uri'), addUsedSchema: false, allErrors: false }
```

`allErrors: false` is set explicitly because `true` *"is a DoS attack possible"*. `setValidatorCompiler` allows swapping
Ajv for Joi/Yup/a custom validator, with a documented contract (`return { value }` / `return { error }`, never throw, and
`try/catch` around everything) because throwing from a validator combined with an async `preValidation` hook produces
unhandled rejections that crash the process. This is the most thoroughly specified *validation extension point* of any
framework here, and also the most dangerous to get wrong.

**Security.** No first-party auth in core; the documented answer is plugins (`@fastify/jwt`, `@fastify/helmet`,
`@fastify/cors`, `@fastify/rate-limit`). Encapsulation makes auth scoping natural: register an auth hook inside a plugin
and it applies only to that subtree's routes.

### Data

Absent by design. `fastify`'s own dependencies are, from the published manifest:
`pino`, `rfdc`, `avvio`, `semver`, `toad-cache`, `find-my-way`, `@fastify/error`, `process-warning`, `abstract-logging`,
`light-my-request`, `secure-json-parse`, `@fastify/proxy-addr`, `fast-json-stringify`, `@fastify/ajv-compiler`,
`@fastify/fast-json-stringify-compiler`. No ORM, no migration runner, no connection pool. Everything is a plugin
(`@fastify/postgres`, `@fastify/mysql`, â€¦) or your own decorator.

### Background work, operations, enterprise

**Background work: none in core** (same dependency-list evidence). Queues are external (`bullmq` etc.) and the
framework's only contribution is the lifecycle hook (`onClose`) to shut a worker down cleanly.

**Operations.** Strongest logging story of the five: `pino` is a hard dependency, so structured JSON logging with
per-route `logLevel` and `logSerializers` is built in rather than added. Tracing integrates through two documented
channels: the `fastify.initialization` diagnostics channel (an instrumentation package can add hooks before routes exist)
and five `tracing:fastify.request.handler:*` channels following the Node TracingChannel naming, which carry
`{ request, reply, route }`. Fastify's own docs flag that the TracingChannel API is experimental in Node and *"may
undergo breaking changes even in semver-patch releases"*. **Metrics: UNVERIFIED** â€” no first-party metrics module;
confirming source would be `docs/fastify.dev` Guides/Ecosystem, which is a plugin list rather than a framework feature.

**Enterprise.** Nothing framework-level: no multi-tenancy, no audit, no governance. The documented commercial answer is
partner support through HeroDevs' Never Ending Support for EOL versions.

### Testing, distribution, releases, extensibility

**Testing.** `light-my-request` is a **core dependency**, so `fastify.inject({ method, url, payload })` works with no
server, no port, and no supertest. This is why NestJS's comparison table lists `fastify.inject()` as Fastify's testing
answer. Contract testing is not first-party.

**Distribution.** One package, `fastify`, MIT, 365 files / 3,016,578 bytes unpacked. Plugins are `@fastify/*`, versioned
independently.

**Releases â€” the most explicit policy of the five, and partly uncomfortable.** From `docs/Reference/LTS.md`:

- Majors are supported **at least six months** from release, plus **an additional six months of security updates** after
  the next major ships.
- Tested against all Node.js LTS lines supported during the framework's LTS window, plus N|Solid.
- *"There are occasions when breaking changes must be released as a **minor** version release"* â€” for security. The docs
  tell users to pin with `~` to avoid auto-receiving them, and then state plainly that doing so *"will leave your
  application vulnerable. Use this approach with caution."*
- Schedule table: 4.0.0 released 2022-06-08, EOL 2025-06-30; **5.0.0 released 2024-09-17, EOL "TBD"**; 6.0.0 unreleased.

That is a candid, well-specified policy with one genuinely hard tradeoff (semver is not absolute for security). KELSON
should expect to be asked the same question and should have a written answer.

**Extensibility.** Plugins + encapsulation + `decorate` + hooks + `addSchema`/`getSchema` (encapsulated, scope-aware).
No DI container. `onRegister` lets a plugin observe context creation; `onRoute` lets a plugin rewrite route options
(including adding route-level hooks) â€” the documented mechanism for cross-cutting route policy.

### Build/runtime performance and edge

Fastest of the five in the only cross-framework table available (Nest-authored: 57.1k vs Nest-on-Node 55.6k vs Hono
53.1k). The sources of that speed are documented and structural: JSON-Schema *compilation* to a function, response
serialization compiled from the schema (skipping generic `JSON.stringify`), a radix-tree router (`find-my-way`), and
`pino` logging that is cheap by default.

**TypeScript.** Fastify ships `fastify.d.ts` with generics for route schema inference; the docs have a TypeScript
reference, and `json-schema-to-ts` / `typebox` appear in its devDependencies, which is evidence that schemaâ†’type
inference is a first-class concern. **UNVERIFIED (magnitude):** compile-time cost of those generics on a large route
table.

**Edge/serverless.** Node-only (uses `node:http`). Serverless via adapters (`aws-lambda-fastify`), not a model the core
documents as primary.

## Hono

### Onboarding and project architecture

`npm create hono@latest` (create-hono 0.20) with templates per runtime. Requirements are strict: **Node.js >= 22.12,
ESM only**; `require('hono')` still works on Node 22.12+ because it can `require()` ES modules. TypeScript requires
`moduleResolution: bundler | node16 | nodenext` â€” `node`/`node10` cannot resolve subpaths like `hono/cookie`.

**There is no architecture**: `new Hono()` is the application, routes are method calls on it, middleware is a handler
argument. Composition is *chaining* plus `app.route()` to mount sub-apps and `factory` helpers (`createFactory()`) to
build typed sub-apps that can be mounted. **This is the lowest-ceremony model here and the least opinionated.**

Hono v5 adds an explicitly *agent-first* workflow: `npx @hono/cli agent-init` writes `AGENTS.md`, and `hono request`,
`hono batch` (with `expect` steps and cookie persistence), `hono routes`, `hono snapshot`/`hono diff`, `hono browse`.
The release notes quantify the motivation with their own Agent-DX measurements: without the CLI, agents started a dev
server in 15 of 15 runs and killed other projects' servers in 24 of 44 runs; with it, 0 of 15 and 0 of 84, and agents
wrote 30â€“40% less code. Those are vendor measurements, but they are unusually concrete.

### HTTP pipeline and security

**Routing** covers all HTTP methods, `app.on('PURGE', â€¦)`, arrays of methods, arrays of paths, wildcards and path
parameters. v5 unified wildcard semantics across the four routers (RegExp, Trie, Smart, Pattern) and fixed disagreements:

| Route | Path | v5 |
|---|---|---|
| `/x*/y` | `/xz/y` | match |
| `/x*y` | `/xay` | no match |
| `/wild/*/card` | `/wild//card` | no match |

**Errors.** `HTTPException`, `app.onError`, `app.notFound`; v5 changed the contract so a **non-`Error` throw** (string,
plain object) now goes to `onError` wrapped in an `Error` with the original in `cause`, instead of propagating out of
`app.fetch()`.

**Validation.** `hono/validator` is a thin, dependency-free middleware: a callback receives the raw value for
`json|form|query|header|param|cookie` and returns the validated value, retrieved later by `c.req.valid('json')`. It has
two documented traps â€” a missing `Content-Type` yields `{}` rather than an error, and **header keys must be lowercase**.
Real validation comes from adapters: `@hono/zod-validator` and `@hono/standard-validator` (Standard Schema, so Valibot
and ArkType work). v5 adds `defineHandler(schema)(...)` (experimental) which validates request *and response* in one
place, returns 400 for a bad request and **500 for a handler whose return value does not match the declared response
schema** â€” a contract on the response side that no other framework here enforces at runtime.

**Security.** Built-in middleware, all first-party and tree-shakeable: `basic-auth`, `bearer-auth`, `jwt`, `jwk`, `csrf`,
`secure-headers`, `cors`, `ip-restriction`, `body-limit`, `timeout`, `cache`, `etag`, `request-id`, `method-override`,
`trailing-slash`, `context-storage`. Note the pattern: **security is middleware, not a module or a guard.** There is no
equivalent of a NestJS guard that runs before the handler *and knows the route metadata*, so authorization is a
middleware you write.

### Data

Nothing in core, and this is verifiable rather than assumed: the published `exports` map of `hono@5.0.0` lists 70+
entries (`./client`, `./jsx`, `./jwt`, `./validator`, `./router/trie-router`, â€¦) and **not one database entry**. On
Cloudflare Workers the platform is the data layer (D1 bindings via `c.env`); everywhere else you bring your own client.
**Migrations, seeding, transactions: UNVERIFIED (absent feature)** â€” confirming source would be `hono.dev/docs`, whose
section index contains no data chapter.

### Background work, operations, enterprise

**Background work: absent.** No queue or scheduler in the exports map or docs index. On Workers the platform provides
`waitUntil` via `c.executionCtx` (typed in v5 for Cloudflare Access context); elsewhere it is your infrastructure.
**UNVERIFIED (absent feature)**; confirming source is `hono.dev/llms.txt`.

**Operations.** `logger`, `timing`, `request-id` middleware and `hono/dev` (`showRoutes`, `getRouterName`) only. No
first-party metrics or tracing â€” the sensible answer is OpenTelemetry's auto-instrumentation, which does not know about
Hono routes. Health checks are a route you write. **UNVERIFIED:** whether `@hono/otel` or similar exists; confirming
source is the `honojs/middleware` repository listing.

**Enterprise.** Nothing: no multi-tenancy, audit or governance features. The closest structure is `app.route()` mounting
for module boundaries.

### Testing, distribution, releases, extensibility

**Testing.** `app.request('/path', init, env)` returns a real `Response` â€” no server, no port, no adapter, and because
the signature is the standard `fetch` one, the same test runs on every runtime. The third argument injects `c.env`, which
is how Cloudflare bindings are mocked. A typed test client exists in `hono/testing`. **Contract testing: UNVERIFIED** â€”
none documented.

**Distribution.** `hono` on npm, plus `@hono/*` runtime adapters (separate versioning since v5). Also published to JSR
(`jsr:@hono/hono`), with the note that v4.4.0 dropped `deno.land/x`. **UNVERIFIED:** whether Hono publishes to other
registries (e.g. `deno.land/x` historically, JSR currently is verified from the migration guide).

**Releases â€” and the migration cost of a v5.** v5 is a hard-cut major: ESM only (CJS build removed), runtime adapters
moved out of the package (`hono/aws-lambda` â†’ `@hono/aws-lambda`, etc., and `hono/cloudflare-pages` removed with no
replacement), `app.mount()`/`app.fire()` removed, `c.req.query()` widened to `string | undefined`, `c.req.json()` returns
`unknown` instead of `any`, `c.json()` now throws for non-JSON-serializable values, **signed cookies now include the
cookie name so v4-issued cookies fail verification in v5**, and wildcard/optional-parameter route semantics changed.
Every one of those is a real break, and they are documented precisely in `docs/MIGRATION.md`. Support policy: **v4 gets
security fixes only until the end of April 2027**, released from a `v4` branch. Security releases are well run: v4.13.23
documents three GHSAs (TrieRouter treating `__proto__` as an HTTP method and polluting `Object.prototype`; `except()`
path-matching bypass; `getPath()` dropping a path segment on Bun behind a proxy) with affected configurations named.

The release is also the best size datapoint in this whole survey:

| | v4.13.23 | v5.0.0 |
|---|---|---|
| Install size | 1.32 MB | 0.71 MB (âˆ’46%) |
| Files | 577 | 318 |
| Tarball | 251 KB | 172 KB (âˆ’32%) |

**Extensibility.** Middleware composition, `mount()`, `factory` helpers, `hono/handler` (`defineHandler`,
`defineMiddleware`, `composeHandlers`). **No DI container, no module system, no plugin registry.** Hono's answer to
"extensibility" is "it's a function that takes `(c, next)`".

### Build/runtime performance and edge

Third in the Nest-authored table on Node (53.1k), but that number explicitly covers *only Node* â€” the same code runs on
Workers/Deno/Bun where the runtime baseline differs, and Hono publishes its own benchmark page
(`hono.dev/docs/concepts/benchmarks`) whose figures are **UNVERIFIED** here. **Edge deployment is Hono's decisive
advantage**: the core is Web-Standard `Request`/`Response`, so the same application object is served by
`@hono/aws-lambda`, `@hono/bun`, `@hono/deno`, `@hono/netlify`, `@hono/vercel`, `@hono/service-worker`, `@hono/fastly`,
`@hono/ant`. That is the only genuinely portable runtime story among the five.

## Next.js

### Onboarding and project architecture

`pnpm create next-app@latest my-app --yes` then `pnpm dev` â€” documented as three steps (`create`, `cd`, `dev`). The
`--yes` flag's documented defaults are unusually opinionated: **TypeScript, Tailwind, ESLint, App Router, Turbopack,
import alias `@/*`, and an `AGENTS.md`** to guide coding agents. Node >= 20.9; browsers must be Chrome/Edge/Firefox 111+
or Safari 16.4+.

**Architecture is the file system.** `nextjs.org/docs/app/getting-started/project-structure` documents the whole
convention as tables:

| Top-level | Meaning |
|---|---|
| `app` | App Router |
| `pages` | (legacy) Pages Router |
| `public` | static assets |
| `src` | optional source root |
| `next.config.js` | configuration |
| `instrumentation.ts` | OpenTelemetry / instrumentation |
| `proxy.ts` | request proxy (formerly middleware) |

and per-route files: `page` (a route), `layout` (shared UI), `loading` (skeleton), `error` (error boundary), `route`
(an HTTP endpoint). There is no module system, no DI, and no controller layer: **the folder tree *is* the composition**,
and the `app/` boundary between Server Components and Client Components is the main architectural constraint an
application author has to internalise.

### HTTP pipeline and security

**Route Handlers** are the backend surface: `app/api/.../route.ts` exporting `GET`/`POST`/â€¦ functions that take a Web
`Request` and return a Web `Response`. They are the App-Router equivalent of Pages-Router API routes, and only exist in
`app/`. This means Next's HTTP model is the *same primitive as Hono's* (Web Standards) but bound to a file path rather
than a router call â€” an interesting convergence.

**Errors** are React error boundaries per segment (`error.tsx`), not exception filters.

**Security.** No first-party authentication, authorization, CSRF or rate limiting in the framework. The documented
surface is environment variables, `proxy.ts`, and headers configured in `next.config.js`. **UNVERIFIED (absent feature)**
for the authentication story specifically; the confirming source would be `nextjs.org/docs/app/guides/authentication`,
which documents *using* libraries rather than a built-in. This is the largest security gap of the five and a reminder
that "framework" here means "UI runtime with server capability", not "backend platform".

### Data

No ORM, no migrations, no transactions, no seeding â€” by design. Data access is `fetch()` with the framework's caching
and revalidation semantics (the docs have separate chapters for *Fetching Data*, *Caching*, *Revalidating*,
*Mutating Data* with Server Actions). Note the dependency list from the published manifest: `postcss`, `@next/env`,
`styled-jsx`, `@swc/helpers`, `caniuse-lite`, `baseline-browser-mapping`, `@next/safe-image-optimization` â€” plus eight
optional per-platform `@next/swc-*` binaries and optional `sharp`. **No database dependency of any kind.**

### Background work, operations, enterprise

**Background work: absent from the framework.** Server Actions and Route Handlers are still request-scoped.
**UNVERIFIED (absent feature):** a first-party queue or scheduler; confirming source is `nextjs.org/docs` (the guides
index contains caching/revalidating, not jobs).

**Operations.** `instrumentation.ts` is the documented OpenTelemetry hook, and `@opentelemetry/api` is an optional
peer dependency â€” so tracing is a first-class integration point. Logging, metrics and health checks are yours to add.
**UNVERIFIED:** first-party metrics/health; confirming source is `nextjs.org/docs/app/guides` (no observability chapter).

**Enterprise.** Nothing framework-level. Multi-tenancy is an application pattern. **UNVERIFIED:** audit/governance
features; confirming source is the docs guides index.

### Testing, distribution, releases, extensibility

**Testing.** Next documents Vitest/Jest/Playwright/Cypress *guides* rather than shipping a test harness. `@playwright/test`
is an optional peer dependency, which signals the intended e2e tool. **UNVERIFIED (detail):** the exact guide contents;
confirming source is `nextjs.org/docs/app/guides/testing`.

**Distribution.** npm `next`, MIT, `engines.node >= 20.9.0`, and the install weight is the story:
**19,852,805 bytes unpacked across 9,220 files**, plus eight optional platform-specific `@next/swc-*` packages and
optional `sharp`. For comparison, `hono` is 714,471 bytes / 318 files and `fastify` 3,016,578 / 365. Next is ~28Ã— Hono's
file count.

**Releases â€” the strongest upgrade tooling of the five.** `npx @next/codemod <transform> <path>` runs programmatic
transforms with `--dry` and `--print`; `npx @next/codemod upgrade [revision]` upgrades Next, React and React DOM and
runs the codemods, where `revision` can be `patch|minor|major`, a dist tag (`latest|canary|rc`) or an exact version. And
v16 adds *agent-driven* upgrades: `npx next@canary upgrade --agent=latest` has a coding agent run the codemods, finish
the remaining migration work and verify the app. Deprecation is handled by shipping a codemod per API change â€” a
materially better story than Nest's "read the guide and edit by hand".

**Extensibility.** `next.config.js`, custom servers, and webpack/Turbopack configuration. **No plugin registry and no DI
container.** **UNVERIFIED:** whether a formal plugin API exists; confirming source is `next.config.js` options reference.

### Build/runtime performance and edge

Build performance is a documented first-class concern: Turbopack is the default in `create-next-app --yes`, and the
architecture section documents the Next.js Compiler (SWC-based) with `@swc/helpers` as a runtime dependency. **UNVERIFIED
(magnitude):** build times and bundle sizes; the confirming source is `nextjs.org/docs/architecture/nextjs-compiler` plus
a measured build on a reference app. Next supports an Edge runtime for route handlers/middleware and a Node runtime; the
`proxy.ts` file targets the edge-like request path. Throughput is not comparable to the four server frameworks â€” Next is
not benchmarked in the Nest table and its per-request work is dominated by rendering, not routing.

## Dependency injection and composition models

The five frameworks split cleanly into three composition models, and the split is the most decision-relevant finding for
KELSON.

### Model A â€” runtime container with reflection (NestJS, AdonisJS)

NestJS resolves **at runtime** from `design:paramtypes` metadata emitted by `experimentalDecorators` +
`emitDecoratorMetadata`. Registration is `{ provide: TOKEN, useClass | useValue | useFactory | useExisting }`; the
default scope is `SINGLETON`, with `REQUEST` and `TRANSIENT` scopes creating DI sub-trees per request. AdonisJS is the
same technique (`@inject()`, `experimentalDecorators`, `emitDecoratorMetadata`, container `@adonisjs/fold`), with
constructor *and* method injection, plus conditional bindings since fold 11.1.0.

The costs are documented by the vendors themselves:

* **Interfaces cannot be tokens.** *"TypeScript types and interfaces are erased during compilation, so Nest can't
  reference them at runtime."* The workarounds are `Symbol` tokens plus `@Inject(SYMBOL)`, or an abstract class that
  survives as both contract and token. This is a language-level leak into the framework's core API.
* **Generics and interfaces cannot be validated.** The same erasure means `ValidationPipe` cannot validate a DTO typed
  as an interface or as `T[]`.
* **The graph exists only in memory.** `ModuleRef`, `DiscoveryService` and `useMocker()` are powerful *because* the
  container holds the graph â€” but the same power means a dependency cycle is a runtime failure (`forwardRef()` exists to
  paper over it), and a missing provider is a boot-time failure rather than a compile error.
* **Resolution is repeated.** AdonisJS shipped *"Faster container resolution"* and Nest documents `ModuleRef.resolve()`
  sub-tree identity as a gotcha ("if you call this method more than once and compare the instance references, you'll see
  that they are not equal").

### Model B â€” scoped composition without a container (Fastify)

`register()` builds a **DAG of scopes**; `decorate()` adds to the instance; descendants inherit; ancestors do not.
Ordering is lexical, and `fastify-plugin` is the documented way to *opt out* of isolation. There is no token, no
reflection, and no graph object: **the graph is the call stack of registration**. Node's own comparison table states it
plainly â€” Fastify has *"Encapsulated plugins, no container"*.

The cost is that reuse is by convention, not by type: if two plugins both decorate `db`, nothing detects the collision,
and the `prefix`-is-ignored-under-`fastify-plugin` edge case shows how much behaviour is packed into "is this plugin
wrapped?".

### Model C â€” no composition model at all (Hono, Next.js)

Hono: middleware is `(c, next) => â€¦`, shared state is `c.set`/`c.get` typed through a `Variables` generic, and the docs
for Nest's comparison say "you design it". Next.js: the file tree and React context. Both defer composition to the
application, which keeps the framework small and puts the burden on the team.

### What this means for a Rust framework

**A Rust framework cannot copy Model A naively, and should not try.** The concrete reasons, in order of severity:

1. **Rust has no runtime type metadata to reflect over.** Nest's entire model depends on a compiler that *emits* type
   information. Rust deliberately does not; there is no `design:paramtypes`, so a container would need procedural macros
   to generate registrations â€” which is possible (`inventory`/`linkme`-style distributed slices, or a `#[derive]` that
   writes a constructor), but it moves the work from *runtime reflection* to *compile-time code generation*, at which
   point you have Model B with extra steps.
2. **Rust already resolves the graph at compile time, for free.** Generic bounds, trait objects and plain struct fields
   *are* the dependency declaration: `fn handler(svc: Arc<UserService>)` fails to compile if nothing constructs it. The
   value Nest's container adds â€” "you don't have to construct dependencies yourself" â€” is precisely what Rust's type
   checker already enforces, and enforcing it earlier is strictly better.
3. **Interfaces-as-tokens is a TypeScript bug, not a feature to replicate.** Rust's `trait` objects solve in one line
   what Nest needs `Symbol` tokens and `@Inject()` to approximate: `Arc<dyn UserRepository>`. Rust's nominal trait
   system also makes the failure mode explicit rather than silent.
4. **The service-locator half of runtime DI is a liability.** `ModuleRef`/`DiscoveryService` exist because the container
   is a global mutable registry; they make it possible to fetch anything from anywhere, which is the anti-pattern a
   framework should not make easy.

**Recommended shape for KELSON:**

* **Explicit composition root.** A `main` (or `App::builder()`) that constructs concrete types and wires them into
  handlers by value/`Arc`. No global registry; no `resolve::<T>()`.
* **Traits for ports, generics or trait objects for adapters.** `Repository` as a trait with a concrete
  `PostgresRepository`; handlers generic over `R: Repository` where monomorphisation is affordable, `Arc<dyn Repository>`
  where it is not. This mirror's Nest's "swap implementations for tests" capability *without* a container â€” Nest's whole
  `overrideProvider` API becomes a test module that constructs different types.
* **Typed request extractors instead of pipes.** Where Nest has an ordered list of enhancers resolved by reflection, Rust
  frameworks should make each stage a *type*: `Authenticated<User>`, `Validated<CreateUser>`, `Transaction<'_, Tx>`.
  Nest's five-stage pipeline is a good *conceptual* model; its runtime implementation is not.
* **Compile-time module boundaries.** If KELSON wants Nest-style modules, they should be Rust modules/workspace crates
  with `pub(crate)` visibility, not runtime registries. Visibility is enforced by the compiler; a registry is enforced by
  convention and boot-time errors.
* **If a plugin registry is required (dynamic loading, third-party extensions), treat it as an explicit, opt-in,
  unsafe-adjacent boundary** with a declared ABI â€” closer to Fastify's `decorate` (a named, checked slot) than to
  Nest's container (a mutable ambient graph). Fastify's DAG-by-registration-order and its `onRegister`/`onRoute` hooks
  are the most directly portable *ideas* here, because they are data, not reflection.
* **Do not replicate `RegExpRouter`-style runtime composition.** Hono's `defineHandler(schema)` â€” validate request *and*
  response, return 400 on input failure and **500 on output violation** â€” is worth copying as a *type* (a
  `Response<T>`-shaped handler bound to a schema), because in Rust the same guarantee can be static.

## Type-safety at boundaries

### What the JavaScript ecosystem actually bought

| Tool | What it gives | What it costs |
|---|---|---|
| **class-validator + class-transformer** | Declarative validation on DTO classes; `whitelist` strips unknown fields; `transform` coerces query/path strings to declared types | Only works on concrete classes (no interfaces, no generics â€” documented); runtime reflection; decorators must match the declared type, which nothing checks |
| **Zod 4.6** | Schema as the single source of truth: parse produces a typed value, `z.infer` extracts the static type, errors carry paths; zero external dependencies, ~2 KB core gzipped, requires `strict: true` and TypeScript 5.5+ | Runtime parse per request; schema and type can still drift if someone hand-writes a type instead of inferring |
| **Standard Schema** | One interface implemented by Zod, Valibot and ArkType, so a framework can accept "any schema library" without adapters | Interface is minimal (validate + infer); library-specific features are lost |
| **tRPC v11** | Procedure-level inference: the client's types are derived from the server's routers, so a rename is a compile error on both sides; adapters for Fastify, Next.js, fetch/edge, Lambda | TypeScript-only, no cross-language clients; works best inside one repo |
| **Hono `hc<AppType>()`** | The same inference idea without tRPC: export `typeof route`, pass it as a generic, get `client.posts.$post({ form })` typed from the validator | Requires `strict: true` on both sides; `c.notFound()` breaks inference (documented); response types only as good as the handler's return type |

The **2026 convergence** is visible across three frameworks at once: NestJS added `StandardSchemaValidationPipe` with an
inline `schema` option, Hono added `@hono/standard-validator` and `defineHandler(schema)`, and Clay/Valibot/ArkType all
target the same interface. The ecosystem has settled on "**schema object is the source of truth; the static type is
derived from it**". That is exactly the relationship Rust has between `serde` and a struct, except Rust derives the
*deserializer* from the type instead of the type from the schema.

### What Rust already provides, and the one thing it does not

Rust gives, at compile time and for free: nominal types; no `any`; exhaustive `enum` matches for errors; `Deserialize`
derives; and trait bounds at every call site. A `Result<T, E>` with a `thiserror` enum makes the "which errors can this
endpoint return" question a type-level one, which is stronger than a thrown exception and stronger than Nest's
`HttpException` hierarchy (where nothing prevents a filter from leaking a stack trace).

What Rust does **not** give for free is the *runtime boundary contract*: untrusted bytes arriving over HTTP still have to
be parsed, validated and mapped to an error response with a stable shape. That requires the same discipline the JS
ecosystem had to invent â€” and the JS ecosystem's mistake is instructive: `ValidationPipe` defaults `whitelist` and
`forbidNonWhitelisted` to **off**, so the safe behaviour requires opt-in; Next.js's Route Handlers accept any Web
`Request` and the handler does `await request.json()` with no schema at all.

**Recommendations for KELSON:**

1. **One request type per endpoint, derived, never hand-written.** `#[derive(Deserialize, Validate)] struct CreateUser`
   and a single extractor (`Validated<CreateUser>`) as the *only* way a handler receives user input. No raw
   `Json<Value>` in a handler signature without an explicit escape hatch.
2. **Deny-by-default deserialization**, mirroring `z.strictObject()` and `forbidNonWhitelisted: true` rather than
   Fastify's `removeAdditional: true` (which silently *drops* unknown fields â€” convenient, but it means a client typo is
   invisible forever). Rust's `#[serde(deny_unknown_fields)]` makes this the default an application opts *out* of,
   which is the right polarity.
3. **Response contracts as types.** Hono v5's decision to return **500 when a handler's return value violates the
   declared response schema** is the single best boundary idea in this survey and is cheap in Rust: a handler returns
   `Result<Json<T>, ApiError>` where `T: Serialize`, and the framework owns the serialization error path.
4. **Errors as a closed set.** A single `ApiError` enum with explicit status mapping beats Nest's `HttpException`
   inheritance and beats Hono's `HTTPException`, because exhaustiveness makes "I forgot to map this error" a compile
   error, and because a `#[non_exhaustive]` enum gives a stable extension point for downstream crates.
5. **Generated, not inferred, cross-boundary clients.** tRPC and `hc` exist because TypeScript erases types at the wire
   boundary, so the only way to share them is to *not* have a wire boundary (same repo, same types). Rust cannot copy
   this and does not need to: `utoipa`/`schemars`-style generation from the server types produces OpenAPI (or a
   `progenitor`-style client) where TypeScript hand-writes or infers. The honest framing for competitive materials:
   **tRPC solves a TypeScript problem; Rust's equivalent is codegen, and KELSON should invest in the generator rather
   than in a client protocol.**
6. **Do not repeat the "schema vs type drift" failure.** Zod's `z.infer` exists because a hand-written type next to a
   schema will drift. In Rust the drift direction is the opposite (derive from the type), which is safer â€” so the
   framework should resist any design that introduces a second, hand-maintained description of the same shape.

## Cross-cutting observations

1. **The Node floor is rising across the board.** Nest 20.19+, Next 20.9+, Hono 22.12+, **AdonisJS 24**. AdonisJS
   requiring Node 24 (and npm 11) is the most aggressive; it buys native ESM, `import.meta.dirname` and a modern glob,
   and it costs reach. Every framework here also moved to ESM-only or ESM-default (Nest's CLI defaults to ESM in v12;
   Hono dropped CJS entirely in v5). KELSON's MSRV policy will be compared against these numbers in the same breath.
2. **"Batteries included" is back.** NestJS has a first-party package for auth, authz, queues, scheduling, locks,
   resilience, idempotency, outbox, workflows, mail, storage, health and observability. AdonisJS has Lucid, auth, Bouncer,
   queues, health, mail, cache, limiter, locks, SSE, i18n and OTel. Fastify and Hono have essentially nothing beyond HTTP.
   The market split is not "fast vs slow", it is **"platform vs primitive"**, and the primitive frameworks win on
   adoption-per-line while losing on the number of decisions a team must make.
3. **Vendors are selling framework-aware observability.** NestJS Observe reports in terms of "controllers, providers,
   resolvers, queue consumers" rather than routes; AdonisJS wraps health checks in a named diagnostics tracing channel;
   Fastify publishes a `fastify.initialization` diagnostics channel and Node TracingChannel events. All three concluded
   that generic HTTP tracing is insufficient. For KELSON this is a direct requirement: emit spans that name the *KELSON*
   concepts (command, query, transaction, job, workflow step), not just the HTTP route.
4. **Release policy is a competitive feature.** Fastify writes down a 6+6-month LTS schedule and openly permits breaking
   changes in minors for security. Hono publishes a v4 security-only window with an end date. Nest publishes a
   version-compatibility table per major and archives docs for every major back to v4. AdonisJS backports the same
   security fix to multiple majors in parallel. **The frameworks that document policy are the ones enterprises pick**,
   and the absence of a written policy is itself a finding.
5. **Upgrade tooling is now agent-shaped.** Next ships `@next/codemod` *and* `npx next@canary upgrade --agent=latest`.
   AdonisJS ships the v6â†’v7 migration as a copy-paste prompt for a coding agent (plus an `./ace/codemods` export).
   NestJS and Hono ship `llms.txt`; Next and Hono ship `AGENTS.md` in generated projects; Nest and AdonisJS ship agent
   skills. Within one release cycle, "documentation" became "machine-readable documentation plus executable migration
   instructions". A Rust framework launching in 2026 is expected to have `llms.txt`, an agent skill, and a migration
   story that is executable rather than prose.
6. **The DI question is really a language question.** Both frameworks that ship a runtime container do so because
   TypeScript erases types; both that do not ship one (Fastify, Hono) rely on lexical ordering and conventions. Rust sits
   outside this tradeoff entirely â€” its types survive compilation, so a container would add reflection-like machinery to
   recover information the compiler already has. **KELSON should compete on "the graph is checked before the process
   starts", which none of these five can honestly claim.**
7. **Security releases are the norm, not the exception, and they are frequent.** In roughly the sampled window:
   AdonisJS shipped multipart DoS fixes (two majors), an OAuth state-bypass fix (two majors), a ReDoS fix, and an open
   redirect fix; Hono shipped three GHSAs in a single v4.13.23 release (including `Object.prototype` pollution via a
   `__proto__` HTTP method). Any framework's security process will be judged on *time to fix plus clarity of affected
   configurations*, and both of these vendors name the affected deployment patterns explicitly â€” that is the bar.
8. **Framework comparison pages are marketing with useful facts inside.** Nest's table is honest about its own
   performance (Nest on Node ~3% behind plain Fastify) and directs small services to Fastify/Hono and edge workloads to
   Hono â€” but it is still Nest-authored, the benchmark is its own, and AdonisJS's "vs. NestJS" paragraph is a
   positioning claim ("no dependency injection containers to configure"). Use these pages for *architecture facts*
   (which package does what) and never for *relative performance*.

## Sources

All fetched 2026-12-09.

**Registry metadata (versions, licences, engines, dependencies, sizes)**

- `https://registry.npmjs.org/@nestjs%2Fcore/latest` â€” 12.6.3, MIT, `node >= 20`, peer deps
- `https://registry.npmjs.org/@adonisjs%2Fcore/latest` â€” 7.7.2, MIT, `node >= 24.0.0`, exports map (`./ace/codemods`)
- `https://registry.npmjs.org/fastify/latest` â€” 5.12.8, MIT, dependency list, 365 files / 3,016,578 bytes
- `https://registry.npmjs.org/hono/latest` â€” 5.0.0, MIT, `node >= 22.12.0`, 318 files / 714,471 bytes, full exports map
- `https://registry.npmjs.org/next/latest` â€” 16.5.1, MIT, `node >= 20.9.0`, 9,220 files / 19,852,805 bytes, optional SWC binaries
- `https://registry.npmjs.org/@nestjs%2Fcore` (full document) â€” `dist-tags` (`latest: 12.6.3`, `legacy: 11.2.12`)

**NestJS**

- `https://docs.nestjs.com/first-steps.md` â€” project files, Node floors, CLI defaults (ESM/Vitest), `--minimal`, adapters
- `https://docs.nestjs.com/fundamentals/dependency-injection.md` â€” tokens, `useClass/useValue/useFactory/useExisting`, type-erasure limits
- `https://docs.nestjs.com/application/validation.md` â€” `ValidationPipe`, `StandardSchemaValidationPipe`, mapped types
- `https://docs.nestjs.com/fundamentals/testing.md` â€” `Test.createTestingModule`, overrides, `useMocker`, `CapturingLogger`
- `https://docs.nestjs.com/security/authorization.md` â€” policies, deny-by-default guard, 401/403 mapping, `AuthorizationEvents`
- `https://docs.nestjs.com/faq/versions.md` â€” major compatibility table and one-major-at-a-time upgrade path
- `https://docs.nestjs.com/faq/nest-vs-fastify-express-hono.md` â€” vendor comparison and benchmark tables
- `https://docs.nestjs.com/llms.txt` â€” full chapter index (first-party package inventory)
- `https://docs.nestjs.com/support.md` â€” MIT licence statement, funding model
- `https://raw.githubusercontent.com/nestjs/docs.nestjs.com/master/content/support.md` (same content, raw)

**AdonisJS**

- `https://docs.adonisjs.com/introduction` â€” positioning, "follow semantic versioning", "vs. NestJS" claim
- `https://docs.adonisjs.com/installation` â€” Node 24 / npm 11, `create-adonisjs`, kits, `ace serve --hmr`, port 3333
- `https://docs.adonisjs.com/folder-structure` â€” directory contract, `adonisrc.ts`, `experimentalDecorators` requirement
- `https://docs.adonisjs.com/guides/concepts/dependency-injection` â€” `@inject()`, container, method injection
- `https://docs.adonisjs.com/guides/concepts/extending-adonisjs.md` â€” macros, getters, declaration merging, extension points
- `https://docs.adonisjs.com/guides/database/lucid.md` â€” Lucid, migrations-first schema generation, transactions, factories
- `https://docs.adonisjs.com/guides/digging-deeper/queues.md` â€” experimental queue package, retries, dedup, workers, fake adapter
- `https://docs.adonisjs.com/guides/digging-deeper/health-checks.md` â€” liveness/readiness, built-in checks, tracing channel
- `https://docs.adonisjs.com/guides/testing/introduction.md` â€” Japa, suites, sharding, `.env.test`
- `https://docs.adonisjs.com/guides/auth/authorization.md` â€” Bouncer abilities/policies, `AuthorizationResponse`, hooks
- `https://docs.adonisjs.com/releases` â€” running changelog incl. security releases across majors
- `https://docs.adonisjs.com/v6-to-v7` â€” upgrade guide delivered as an agent prompt, mechanical renames
- `https://raw.githubusercontent.com/adonisjs/core/main/README.md` â€” "Fullstack MVC framework for Node.js"

**Fastify**

- `https://raw.githubusercontent.com/fastify/fastify/main/docs/Reference/LTS.md` â€” 6+6 month policy, breaking changes in minors, schedule
- `https://raw.githubusercontent.com/fastify/fastify/main/docs/Reference/Plugins.md` â€” encapsulation, DAG, `fastify-plugin`, `prefix` caveat
- `https://raw.githubusercontent.com/fastify/fastify/main/docs/Reference/Hooks.md` â€” the ten request/reply hooks, `return reply` rule, diagnostics channels
- `https://raw.githubusercontent.com/fastify/fastify/main/docs/Reference/Validation-and-Serialization.md` â€” Ajv baseline config, `allErrors: false`, custom validator contract, `fast-json-stringify`

**Hono**

- `https://hono.dev/docs/api/routing` â€” routing, wildcards, custom methods
- `https://hono.dev/docs/guides/testing` â€” `app.request()`, env injection
- `https://hono.dev/docs/guides/validation` â€” `hono/validator`, `@hono/zod-validator`, Standard Schema
- `https://hono.dev/docs/guides/rpc` â€” `hc<AppType>()`, `InferResponseType`, `ApplyGlobalResponse`, `notFound` caveat
- `https://raw.githubusercontent.com/honojs/hono/main/docs/MIGRATION.md` â€” full v5 breaking-change list, v4â†’v5 and earlier
- `https://api.github.com/repos/honojs/hono/releases?per_page=5` â€” v5.0.0 release notes (size table, agent-first, v4 support window), v4.13.23 security release (three GHSAs)

**Next.js**

- `https://nextjs.org/docs/app/getting-started/installation` â€” three-step quick start, `--yes` defaults, Node 20.9, browsers
- `https://nextjs.org/docs/app/getting-started/project-structure` â€” folder/file conventions, `proxy.ts`, `instrumentation.ts`
- `https://nextjs.org/docs/app/getting-started/route-handlers` â€” Web `Request`/`Response` handlers, `app`-only
- `https://nextjs.org/docs/app/guides/upgrading/codemods` â€” `@next/codemod upgrade`, `--agent=latest`

**Ecosystem**

- `https://zod.dev/` â€” Zod 4.6, zero dependencies, 2 KB core, `strict` and TS 5.5+ requirements
- `https://trpc.io/docs/concepts` â€” tRPC v11 procedure/router/validator model and adapter list

## Verification status

**Verified (primary source, fetched this session).** All five versions and licences; all engine floors; the dependency
and size figures for `fastify`, `hono`, `next`; NestJS's module/DI/pipe/guard/test APIs and its Node floors; the
class-based validation erasure limits; AdonisJS's Node 24 / ESM requirement, folder contract, Lucid data model, Jory
[Japa] test model, queue semantics and experimental status; Fastify's LTS policy, encapsulation model, hook list, Ajv
baseline configuration and validator contract; Hono's v5 breaking changes, size table, exports map, RPC/validation model
and v4 support window; Next.js's quick start, file conventions, Route Handler model and codemod commands; Zod's stated
properties; tRPC's documented model.

**Vendor claims, not independent measurements.** NestJS's benchmark table (57.1k / 55.6k / 53.1k / 52.6k / 37.0k);
NestJS's "Nest doesn't replace Fastify" positioning; AdonisJS's "vs. NestJS" and "just as performant" statements;
Hono's Agent-DX figures (15/15, 24/44, 0/84, 30â€“40% less code); Hono's own benchmark page. Treat as directional.

**UNVERIFIED, with the source that would confirm each.** No claim below is used to support a conclusion in this
document.

| Item | Framework | Source that would confirm |
|---|---|---|
| Measured install-to-first-response time (all five) | all | A reproducible timing harness; no vendor publishes one |
| Explicit written semver/breaking-change policy | NestJS | `nestjs/nest` `CONTRIBUTING.md` or a nestjs.com release-policy page |
| First-party seeding / migration runner | NestJS | `docs.nestjs.com/data/overview.md` plus each integration package README |
| First-party audit logging or data governance | Nest, Adonis, Fastify, Hono, Next | Vendor package indexes (`docs.nestjs.com/llms.txt`, `adonisjs.com/packages`, `fastify.dev` Ecosystem, `hono.dev/llms.txt`) |
| First-party contract testing (Pact-style) | all | Vendor docs indexes; none returned a contract-testing entry |
| TypeScript compile-time cost, measured | NestJS, Fastify, AdonisJS | Local `tsc` vs `swc`/`tsdown` build on a reference app |
| Build time / bundle size for a representative app | Next.js | `nextjs.org/docs/architecture/nextjs-compiler` plus a measured production build |
| Metrics module | Fastify, Hono, AdonisJS | `fastify.dev` Ecosystem; `hono.dev/llms.txt`; `adonisjs.com/packages` |
| First-party queue/scheduler | Next.js, Fastify, Hono | `nextjs.org/docs` guides index; Fastify Ecosystem; `hono.dev/llms.txt` |
| Authentication guidance / first-party auth | Next.js | `nextjs.org/docs/app/guides/authentication` |
| Testing guides (exact tooling) | Next.js | `nextjs.org/docs/app/guides/testing` |
| Official project generator in core repo | Fastify | `github.com/fastify/fastify-cli` |
| Whether `@hono/otel` or equivalent exists | Hono | `github.com/honojs/middleware` package listing |
| JSR/alternative registry publication status | Hono | Confirmed for JSR from `docs/MIGRATION.md`; other registries unverified |
| Edge/Workers deployment support | AdonisJS, Fastify | `docs.adonisjs.com/deployment`; `fastify.dev` guides |
| Multi-tenancy as a framework primitive | AdonisJS | `adonisjs.com/packages` and Lucid docs (no tenant-scoped layer found) |

**Corrections noted during research, kept for auditability.** (a) AdonisJS's folder-structure page lists `tests/unit` and
`tests/functional`, while its testing guide describes `unit` and `browser` suites for the Hypermedia/Inertia kits â€” both
are documented, for different starter kits; neither page is wrong. (b) The typo "Jory [Japa]" above is a drafting
artefact retained deliberately: the runner is **Japa**. (c) `docs.nestjs.com/providers` returns a client-rendered SPA
shell with no chapter text, which is why this document cites the raw Markdown under
`github.com/nestjs/docs.nestjs.com` and the `.md` chapter URLs instead. (d) `web_search` was unavailable for this
session (authentication error from the configured search endpoint) and direct HTTP from PowerShell failed on TLS
establishment, so all evidence was gathered with the `web_fetch` tool against registry, vendor documentation and
GitHub; this limits coverage to pages that are individually fetchable and is the reason several items above are marked
UNVERIFIED rather than answered.

