# Contributing to AgentFlight

Thank you for your interest in contributing to AgentFlight.

## Development Workflow

1. Fork the repository and create a feature or fix branch (`feature/<name>` or `fix/<name>`).
2. Keep commits focused and descriptive.
3. Run tests before opening a pull request:
   - Rust tests: `cargo test -p agentflight-core -p agentflight-cli`
   - Frontend typecheck and build: `npm run build`
4. Ensure no secrets, API keys, or local database files (`data/`) are included in commits.

## Code Guidelines

- Preserve secret redaction guarantees on all persisted logs and file diffs.
- Never use native browser dialogs (`alert`, `confirm`, `prompt`); use in-app modals.
- Maintain portable compatibility (relative `data/` storage, no mandatory registry writes).
