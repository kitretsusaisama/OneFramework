# __PROJECT_NAME__

__PROJECT_DESCRIPTION__

A Kelson application generated with the `--with-starter` template.

## What is included

- A Rust application crate (`Cargo.toml` and `src/lib.rs`).
- A Kelson module manifest (`module.toml`).
- A browser application shell (`web/index.html` and `web/app.js`).
- HTML error pages for 404, 500, and maintenance responses.
- Playwright browser smoke tests for authentication and notes workflows.

## Getting started

1. Install the Kelson CLI and the Rust toolchain required by your workspace.
2. Review `module.toml` and the generated crate manifest.
3. Configure the application and its required runtime services for your environment.
4. Start the application using the command supported by the Kelson CLI version installed in your environment.
5. From `e2e/`, install the Node.js test dependencies and run the Playwright suite.

## Configuration and security

Do not commit credentials, signing keys, production tokens, or environment-specific secrets.
Supply secrets through the deployment environment or an approved secret manager. Review
authentication, authorization, tenant scoping, CORS, cookie, and rate-limit settings before
exposing the application to untrusted networks.

## Browser tests

The `e2e/` directory contains smoke tests and its own `package.json` and Playwright
configuration. Install its dependencies separately from the Rust workspace. Configure the
base URL and test credentials using the environment variables expected by the test files.

## Project structure

- `src/` — application Rust source.
- `module.toml` — Kelson module metadata.
- `web/` — browser shell and client-side application code.
- `resources/views/errors/` — static error response pages.
- `e2e/` — browser-level smoke tests.

This README is part of the generated project template. Replace this text with application-
specific setup, operational, and contribution instructions as the project evolves.
