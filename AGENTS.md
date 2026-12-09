# kenjo-cli

- **Live account:** every `kenjo` command acts on the signed-in person's real Kenjo account. Explore with reads and `--dry-run`; write only when asked.
- **API reference:** `openapi.yaml`. `x-source: observed` = called live; `client-code` = read from Kenjo's web-app JavaScript only. Update it with whatever you learn about an endpoint.
- **Exploring the API:** `kenjo api GET <path>` (hidden command; uses the saved login, `{me}` = user id, `--write` for anything that can change data). Logging in: `kenjo login --help`.
- **Checks:** `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`. CI (`.github/workflows/ci.yml`) runs these plus an `openapi.yaml` lint.
- **Release:** push an annotated tag `vX.Y.Z`; its message becomes the release notes (`.github/workflows/release.yml`).
