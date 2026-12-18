# Developing burrow

`CLAUDE.md` holds the architecture and the LeafWiki API facts found on a real
instance. Read it before changing behaviour.

## Commands

burrow is a Rust crate (stable Rust); nothing else is needed to build or test it.

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                        # unit tests, no network
cargo test -- --include-ignored   # also every tool against a real LeafWiki
```

Run all of them before every commit; CI runs the same, plus `cargo test` on
Windows and macOS.

`cargo test` covers the configuration, the sign-in and session handling against
a fake LeafWiki (`src/http.rs`), tool behaviour that needs no real wiki
(`src/tools/tests.rs`), argument validation and the answer formats.
`lists_the_released_tools` compares `tools/list` with `tests/golden/`: tool
names, parameters, descriptions and hints are a contract with the Mamami plugin
and with every model prompt, so a change there is deliberate and updates the
golden files with it.

The real-wiki tests (`tests/wiki/`) are ignored by a plain `cargo test` because
the first run downloads the LeafWiki release named in `tests/wiki/leafwiki.rs`
into `target/tmp/leafwiki/` and compares it with the `.sha256` file of the same release (that
catches a corrupted download, not a tampered release). Each test starts LeafWiki on
a free local port with throwaway data, revisions and link refactoring on, plus
an editor and a viewer account, and talks to burrow over stdio as an MCP client
does. The tool scenario fails if a tool was never called, so a new tool needs a
step there. `cargo test --release -- --include-ignored` tests the release build;
`BURROW_BIN=<path> cargo test --test wiki -- --ignored` tests another one.

Tool definitions are sent to the model on every request. After changing a tool
description or schema, compare the size of `tools/list` before and after, and
update the token figures under "Tools" in `README.md`.

## Moving to a new LeafWiki release

1. Change `LEAFWIKI_VERSION` in `tests/wiki/leafwiki.rs`.
2. `cargo test -- --include-ignored`. Fix what broke; record new API facts in `CLAUDE.md`.
3. Update the version in "Tested against" in `README.md`, the heading "LeafWiki API
   facts (vX.Y.Z)" in `CLAUDE.md`, the version in the first comment of `src/wiki.rs`,
   and add a line to the changelog.

The weekly `upstream` workflow opens an issue ("Upstream: LeafWiki … is out") when
the pinned version is behind the latest release.

## Releasing

1. Bump `version` in `Cargo.toml` (the only place it lives) and run
   `cargo build` so `Cargo.lock` follows. Turn `## Unreleased` in the changelog
   into `## X.Y.Z — YYYY-MM-DD`.
2. Commit, tag `vX.Y.Z`, push both.
3. The `release` workflow checks that the tag matches `Cargo.toml` and the
   changelog, runs the CI checks on the tag, builds the five binaries and
   `burrow.mcpb` (`mcpb/build.sh`), starts the bundle on macOS and Linux
   (`mcpb/smoke.sh`), publishes a GitHub Release with the files, `SHA256SUMS`
   and the changelog section, then publishes `server.json` to the MCP Registry
   with the new version, bundle URL and checksum. The binaries and the bundle
   get a GitHub provenance attestation (`gh attestation verify <file> --repo
   RedFoxxo/burrow`).
4. `cargo publish` puts the crate `burrow-mcp` on crates.io (needs the
   crates.io sign-in; not automated yet).

The MCP Registry signs in with the workflow's own GitHub identity, so no token
is stored; it only accepts names under `io.github.RedFoxxo/`. `server.json` in
the repository holds the listing's text and settings; the workflow fills in
the release.

`mcpb/manifest.json` is the bundle's manifest (the settings Claude Desktop asks
for); the build adds the version and the tool list from `tests/golden/`. On
macOS and Linux the bundle starts `/bin/sh server/launch.sh`, never the binary
directly: Claude Desktop on macOS extracts bundle files without the execute bit
(mcpb issue #294) and may keep the quarantine flag, and the launcher fixes both
and picks the Linux build for the CPU. `mcpb/smoke.sh` reproduces those
conditions.

The asset names (`burrow-linux-x64`, `burrow-linux-arm64`, `burrow-macos-x64`,
`burrow-macos-arm64`, `burrow-windows-x64.exe`) are a contract with
`install.sh` and `install.ps1`: never rename them. Linux builds are static
(musl), so one file runs on every distribution. TLS is aws-lc-rs, which compiles C: the
musl jobs install `musl-tools` and build with `CC_<target>=musl-gcc` (clang with the host's
glibc headers fails to link), and the Dockerfile's build stage needs `build-base`.
A local `cargo build --target x86_64-unknown-linux-musl` needs `musl-gcc` too.

## Directories (Glama)

Glama lists burrow from the default branch, `stable`, which the release
moves forward, and scores the tool descriptions from `tools/list`. Descriptions
are graded per tool and the weakest weighs most: each says what the tool
answers, when to use it and which neighbouring tool instead, and every
parameter has a description. `glama.json` names the maintainers who can claim
the listing.

Glama does **not** build the repository's `Dockerfile` (that one is for
`docker build` users). It generates its own image from the form at
<https://glama.ai/mcp/servers/RedFoxxo/burrow/admin/dockerfile>, runs burrow
under `mcp-proxy` and lists its tools. The form's values live only on Glama;
this is their record, to paste back if the form is ever reset:

| Field | Value |
|---|---|
| Pinned commit SHA | the release's commit: `git rev-parse 'vX.Y.Z^{commit}'` |
| Placeholder parameters | `{"LEAFWIKI_URL": "https://wiki.example.com"}` |

Build steps:

```json
[
  "apt-get update && apt-get install -y --no-install-recommends build-essential ca-certificates curl && rm -rf /var/lib/apt/lists/*",
  "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable --profile minimal",
  ". \"$HOME/.cargo/env\" && cargo build --release --locked",
  "install -m 0755 target/release/burrow /usr/local/bin/burrow"
]
```

CMD arguments: `["mcp-proxy", "--", "burrow"]`. Glama's image has the npm
`mcp-proxy` (6.9.0), which passes the container's environment to burrow, so
the placeholder `LEAFWIKI_URL` reaches it; without that placeholder burrow
stops at "LEAFWIKI_URL is required". Glama joins the build steps into one
`RUN` after cloning the repository into `/app`; this setup, rebuilt from a
Glama build log, lists 39 tools over `/mcp`.

Environment variables JSON schema (burrow answers `tools/list` with only the
placeholder URL; it signs in on the first tool call):

```json
{
  "type": "object",
  "properties": {
    "LEAFWIKI_URL": { "type": "string", "description": "Wiki root, e.g. https://wiki.example.com" },
    "LEAFWIKI_USERNAME": { "type": "string", "description": "LeafWiki username or email" },
    "LEAFWIKI_PASSWORD": { "type": "string", "description": "Its password" },
    "BURROW_READ_ONLY": { "type": "string", "description": "true offers only the read_ tools" }
  },
  "required": ["LEAFWIKI_URL"]
}
```

After each release: put the new commit in **Pinned commit SHA**, save, start a
build, and once it passes, make a release from the same page.

## Install scripts

`install.sh` (Linux, macOS) and `install.ps1` (Windows PowerShell 5.1 and
later) download a release file, check it against `SHA256SUMS` and install it.
Users run them from `main` (`curl … | sh`, `irm … | iex`), so a change there
reaches everyone at once; CI runs both against the latest release on Linux,
macOS and Windows, twice each.

The Mamami installer runs these scripts too. Their default folders
(`~/.local/bin`, `%LOCALAPPDATA%\Programs\burrow`) and settings
(`BURROW_VERSION`, `BURROW_INSTALL_DIR`, `BURROW_NO_MODIFY_PATH`) are a
contract with it: keep them.
