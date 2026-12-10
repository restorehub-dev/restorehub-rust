# Security Policy

## Reporting a vulnerability

Please do **not** open a public issue for security problems. Email
**security@restorehub.net** (or support@restorehub.net) with a description, reproduction
steps and the affected version. We aim to acknowledge reports within 2 business days
and to ship a fix for confirmed issues as quickly as possible.

## Supported versions

Only the latest 1.x release receives security fixes.

## Handling API keys

Never commit `rh_...` API keys or widget webhook secrets (`whsec_...`). Load them from
the environment (`RESTOREHUB_API_KEY`) or a secret manager.
