# Security

## Supported versions

Only the latest release gets security fixes.

## Reporting a vulnerability

Do not open a public issue. Use [Report a vulnerability](https://github.com/m10rten/sortline/security/advisories/new) on GitHub, which only the maintainers can read.

Include the version, the platform, and the smallest configuration and message that show the problem.

## What counts

Sortline is meant to receive messages from people you do not trust. A message that crashes the process, reads memory it should not, or takes far longer than its length explains is a vulnerability.

Routes, examples and regular expressions come from the developer and are trusted. A slow regular expression passed to `matches` is therefore not a vulnerability in sortline. Neither is a wrong classification: do not use an intent as the only check before something that needs permission.
