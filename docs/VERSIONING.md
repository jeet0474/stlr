# Versioning

Releases follow [Semantic Versioning 2.0.0](https://semver.org): `MAJOR.MINOR.PATCH`, with changes recorded in
[CHANGELOG.md](../CHANGELOG.md) in the [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) format.

| Part | Raised for | Resets |
|---|---|---|
| MAJOR | Breaking changes to the public API | MINOR and PATCH to 0 |
| MINOR | New features that keep compatibility | PATCH to 0 |
| PATCH | Bug fixes, documentation, internal improvements that keep compatibility | |

## Before 1.0.0 (now)

Any `0.x.y` version is initial development: the public API can still change.

- `0.0.0`: the project set up. `0.0.x`: small development changes (fixes, configuration, documentation, cleanup).
- `0.x.0`: a feature milestone (new modules, features, major functionality).
- Breaking changes are allowed in any `0.x` release. A break that significantly affects an existing feature or
  interface raises MINOR.

## From 1.0.0

`1.0.0` is the first stable public API. From then on SemVer applies strictly: anything that breaks compatibility
raises MAJOR.

## Pre-releases

`X.Y.Z-alpha.N` (early), `X.Y.Z-beta.N` (feature-complete, testing), `X.Y.Z-rc.N` (release candidate), then `X.Y.Z`.
A pre-release sorts before its release. On GitHub it is marked as a pre-release, and npm gets it under the `next` tag.

## Rules

1. Every published version is unique and never reused or overwritten.
2. Versions only go up, following the rules above.
3. Every release has a CHANGELOG.md entry; its release notes are taken from that entry.
4. A commit does not need a new version; a release does.
5. Build metadata (`+...`) is not used.

## What one version covers

All packages share one version: the Rust crates, the C library and the `stlr` command, the Python package, the npm
package and the web player. Two things are numbered on their own, because files and programs outlive releases:

| Number | Where | Raised when |
|---|---|---|
| File format version (now 2) | Byte 4 of every `.stlr` file ([SPEC.md](../SPEC.md)) | The file layout changes incompatibly. New optional features use `req` in the timeline instead. |
| C API number (now 3) | `STLR_API_VERSION`, `stlr_api_version()` | Functions or structs are added. Existing ones never change; a host checks `>= N`. |

A package release that raises either number says so in its changelog entry.

## Releasing

```sh
python scripts/version.py 0.2.0           # writes the version into every Cargo.toml, pyproject.toml, package.json
# add "## [0.2.0] - YYYY-MM-DD" to CHANGELOG.md, commit
git tag v0.2.0 && git push origin v0.2.0  # .github/workflows/release.yml builds and publishes
```

`python scripts/version.py` with no arguments checks that every file has the same version (CI runs it).
The release workflow refuses a tag that is not SemVer, does not match the files, or has no changelog entry.
