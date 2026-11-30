# Poke the mirroring server after a sync that pushed ([mirror] poke_url)

Requested by yman-tracker-server (owner's answer of 2026-11-30). Specified in
`/pro/tools/yman-tracker-server`: `docs/git-mirror.md`, section 5, and `docs/api.md`,
section 10.

## What

A setting in the tracker's `.yman/config.toml`: the key `poke_url` in a table `[mirror]`, with
a value of the form `<base url>/api/v1/mirror/poke/<poke_key>`. The server mirrors the repository
and polls it every 30 seconds; the call brings that delay down to seconds.

- yman sends one `POST` with no credential and no body to the URL after a `yman sync` that exits
  0 and pushed at least one commit; never after `sync --no-push`.
- The server always answers `202`. A failure of the call (network, any other status) prints one
  `warning:` line and changes no exit code.
- A build without the `cloud` feature has no HTTP client and ignores the key without a warning.
- At `v0.10.0` an unknown table prints
  `warning: .yman/config.toml: unknown key mirror ignored` on every command
  (`src/config.rs:29-38`, `:48-51`, `:437-439`); from this release the table is known in every
  build.

## Depends on

The HTTP client of the `cloud` feature (the cloud-mode slices of `yman-cloud.md`, section 9).
The config part (the table is known, no warning) can land before it.

## Done when

- The key is read, the call is made under the rule above, with tests that use a local listener
  and never the network; `docs/commands.md` and `docs/storage.md` document the key.
- A release is cut; yman-tracker-server then drops its mark
  `unverified (yman: poke_url, not yet released)`.
