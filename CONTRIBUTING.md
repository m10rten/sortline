# Contributing

Open an issue before a large change, so we can agree on the approach first. [SDK.md](SDK.md) describes the intended behaviour. A change in behaviour changes that file too.

By contributing you agree that your work is licensed under [Apache-2.0](LICENSE), and that you follow the [code of conduct](CODE_OF_CONDUCT.md).

## Layout

| Folder            | Contents                                           |
| ----------------- | -------------------------------------------------- |
| `crates/sortline` | The engine, in Rust, without dependencies          |
| `packages/node`   | The Node package: TypeScript around a native addon |

## Build and test

You need stable Rust, Node 22.18 or later, and pnpm 12.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

cd packages/node
pnpm install
pnpm build
pnpm test
```

`pnpm test` checks the types first, then runs the tests. Run `pnpm build` again after changing Rust or TypeScript source.

## Commits

The changelog is made from the first line of each commit, so write it for someone who uses the package: "Add thresholds per route", not "fix stuff". Squash a pull request to one commit per change.

## Versions

Sortline follows [semantic versioning](https://semver.org). The npm package and the crate always have the same version.

| Raise   | When                                                                                        |
| ------- | ------------------------------------------------------------------------------------------- |
| `major` | Existing code, types or configuration stop working, or a minimum Node or Rust version rises |
| `minor` | Something is added                                                                          |
| `patch` | Something is fixed                                                                          |

Before 1.0.0, a breaking change raises `minor`. A change in scores or synonyms counts as breaking, because it can move messages to another route.

## Releasing

A maintainer starts the [Release workflow](.github/workflows/release.yml) by hand on `main` and chooses what to raise. It sets the version, writes [CHANGELOG.md](CHANGELOG.md), tests on every platform, tags, and publishes. Nothing else publishes, and versions are not changed by hand.

If publishing fails halfway, use "Re-run failed jobs". Versions that are already published are skipped.
