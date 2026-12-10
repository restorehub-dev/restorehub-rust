# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [1.0.0] - 2026-12-10

### Added
- Initial release: all 182 operations of the Restore Hub v1 OpenAPI spec, generated from
  `spec/openapi.json` by a committed generator.
- Typed errors for the error envelope, including plan errors (`plan`, `requiredPlan`,
  `limit`, `upgradeUrl`, `retryAfter`).
- Automatic retries honoring `Retry-After` (429 on any method, 5xx/network errors on GET only).
- Auto-pagination for cursor (`nextCursor`) and page (`pagination.totalPages`) lists.
- Webhook signature verification for `X-RestoreHub-Signature`.
