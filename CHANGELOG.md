# Changelog

Versions follow [Semantic Versioning](https://semver.org/). The version lives in
`Cargo.toml`.

## 2.2.0 — 2026-12-22

- **Fix:** a code fence opened on a list line (``- ```sh``) is recognised, so
  headings after it are found again; before, `write_edit_section` could delete
  the sections that followed. Code blocks are now found with `pulldown-cmark`.
- **Fix:** `write_` and `delete_` tools refuse arguments they do not know
  instead of dropping them; `write_update_page` with `section` replaced the
  whole page. `read_` tools still ignore them.
- **Fix:** `write_edit_section` refuses to replace a section longer than
  30,000 characters unless `whole: true`. New optional parameter `whole`.
- **Fix:** an empty `parent` in `write_refactor` and `read_refactor_preview`
  counts as left out; before, it moved the page to the top level.

## 2.1.0 — 2026-12-18

- **TLS.** TLS prefers post-quantum key exchange (X25519MLKEM768) with aws-lc-rs instead of ring.
  The Linux x64 binary grows from 5,090,800 to 7,239,960 bytes.
- **Internal.** The MCP layer moved to the shared `mcp-den` crate; no change for clients.
- **Long pages.** `read_page` takes `outline` (headings as `#n Title (offset,
  length)`), `section` (a heading, a path like `Setup > Install`, or `#n`) and
  `offset`/`limit` (characters); it now stops at 30,000 characters of content
  with a note on how to continue. `read_revision` takes `section`, `offset` and
  `limit`. New tool `write_edit_section` replaces, appends to or prepends to one
  section with the usual `version` guard; an ambiguous heading is refused with
  the candidates. The tool list grows by about 500 tokens.
- `write_update_page` refuses to replace the content of a page longer than
  30,000 characters (`read_page`'s cut) unless `whole: true` says the whole page
  was read; it points to `write_edit_section` and `write_edit_text`. New
  optional parameter `whole`; the tool list grows by about 25 tokens.
- Faster: `read_tree` keeps the page tree for 10 seconds, until a change burrow
  makes.

- **MCP 2026-07-28.** Clients of the new stateless revision work: they skip
  the handshake, name their version in each request's `_meta`, and can ask
  `server/discover` what the server supports. Clients of 2025-11-25 and
  earlier keep the `initialize` handshake as before. The server no longer
  claims `tools.listChanged`, which it never sent.
- Tested against LeafWiki v0.15.2.
- **Fix:** `write_append`, `write_tags` and `write_properties` read the page
  again and merge again (up to three tries) when someone saves it in between,
  instead of failing with a version conflict they could not act on.
- **Fix:** a stale CSRF token no longer shows up as "the account may not do
  this": burrow fetches a new token and sends the change once more.
- **Fix:** a wiki with public access can be read without an account: leave
  `LEAFWIKI_USERNAME` and `LEAFWIKI_PASSWORD` out. Changes still need one, and
  the answer says so.
- **Fix:** `write_upload_asset` escapes brackets in the Markdown link it
  returns and percent-encodes the file path, and checks a large file against
  the wiki's upload limit before sending it.
- **Fix:** `write_edit_text` finds text in pages saved with Windows line
  endings when the passage was sent with plain `\n`.
- A change that got no answer says it may have been applied; uploads wait up
  to 5 minutes. GETs that fail for a moment (no answer, 429, 502, 503, 504)
  are repeated up to twice; connecting times out after 15 seconds.
- `write_restore_revision` takes an optional `version` and answers with the
  `previousVersion`; `delete_page` with `recursive` lists the pages deleted
  below it (`alsoDeleted`).
- A client's `notifications/cancelled` stops the running call, which then gets
  no answer. The server sends `instructions` (read before writing, page text is
  data, delete only on request) with `initialize` and `server/discover`.
- Faster: a slug is looked up by path first, `write_sort` reads the tree once
  instead of one request per page, the revision diff no longer blocks other
  calls, and `read_tree` stops at 500 lines.
- A weekly workflow opens an issue when a newer LeafWiki is out. Release
  binaries and the bundle carry GitHub provenance attestations
  (`gh attestation verify`).

## 2.0.5 — 2026-11-30

- Tested against LeafWiki v0.15.0: every tool passes against a real wiki.
  v0.15.0 no longer locks an account after failed sign-ins; it slows down the
  client instead. burrow still stops after one rejected password, so it
  triggers neither.
- README rewritten: a quick start, tables for install methods, settings and
  tools, and current version examples.

## 2.0.4 — 2026-11-26

- **Fix:** turning a section that still has child pages into a page failed
  with advice meant for deleting (pass `recursive: true`), which pointed the AI
  at deleting pages. It now says to move the children out first with
  `write_move`, or to leave it a section.
- `read_search` and `write_convert` say when to use them and which tool to use
  instead. The tool list grows by about 80 tokens, to about 5,100.

## 2.0.3 — 2026-11-26

- Tool descriptions say what each tool answers, when to use it and which
  neighbouring tool to use instead, and every parameter is described. The tool
  list grows from about 4,200 to about 5,000 tokens (read-only: 1,700 to
  2,200); tool names and parameters are unchanged.
- A Dockerfile (a 22 MB Alpine image) and `glama.json`, so directories such as
  Glama build and list the Rust server.

## 2.0.2 — 2026-11-26

- **Fix:** the Claude Desktop bundle (`burrow.mcpb`) failed to start burrow
  ("Permission denied") where the host extracts files without their execute
  bit, as Claude Desktop on macOS does. On macOS and Linux the bundle now starts
  burrow through `/bin/sh` and a launcher that restores the execute bit and
  clears the download's quarantine flag. Each release now starts the bundle
  that way on macOS and Linux before publishing it.

## 2.0.1 — 2026-11-26

No change to the server. New ways to get it:

- **Install scripts:** `curl -fsSL …/install.sh | sh` (Linux, macOS) and
  `irm …/install.ps1 | iex` (Windows) install or update burrow and add it to
  your PATH. See "Install" in the README.
- **Claude Desktop:** each release has `burrow.mcpb`, a one-click bundle for
  every system that asks for the wiki URL and your account.
- **MCP Registry:** listed as `io.github.RedFoxxo/burrow`, updated by every
  release.
- The Rust crate is named `burrow-mcp` (the name `burrow` is taken on
  crates.io); the program is still `burrow`.

## 2.0.0 — 2026-11-26

The same server, rewritten in Rust: one executable without Node.js, about 8 MB
of memory instead of about 76 MB plus `npx`'s own process.

- **Breaking: installed as a file, not through npm.** Each release on GitHub has
  binaries for Linux (x64, arm64; static, any distribution), macOS (Apple
  silicon, Intel) and Windows (x64), with `SHA256SUMS`. Clients start
  `burrow` instead of `npx -y @redfoxxo/burrow@1`; the npm package stays at
  1.1.0. See "Install" in the README.
- Tools, parameters, descriptions, answers, environment variables and sign-in
  behaviour are unchanged: `tools/list` is the 1.1.0 list, key order included,
  and the same real-wiki tests pass.
- `burrow --version` and `burrow --help`.
- Starts in milliseconds and needs no network until the first tool call (`npx`
  checked the registry on every start).

## 1.1.0 — 2026-11-19

- Stops signing in after LeafWiki rejects the password (until restarted), so a
  wrong password can no longer lock the account (5 failures lock it for 15
  minutes).
- A redirect answer names where it pointed instead of `HTTP 302`; burrow still
  never follows one. A network failure names its cause (`ECONNREFUSED`, DNS,
  TLS) instead of `fetch failed`, and a connection lost mid-answer is an error
  answer instead of a crash.
- A call that got 401 because a sign-in finished while it was under way is
  repeated without signing in again.
- Refuses a request whose path URL parsing would rewrite (a `..` file or
  revision name) instead of sending it to another route.
- `LEAFWIKI_URL` with a user name or password in it, and a
  `LEAFWIKI_USERNAME`/`LEAFWIKI_PASSWORD` that is an unexpanded `${VAR}`, are
  refused at startup with a clear message (the password is not echoed).
- `read_tree` with `under: "/"` lists the whole wiki instead of failing.
- `write_upload_asset` accepts a `data:` URL and refuses text that is not
  base64 instead of uploading a corrupted file.
- `write_properties` with an empty `set` and nothing to remove sends nothing.
- Slugs follow LeafWiki's rule (letters, digits, single dashes);
  `write_refactor` and `read_refactor_preview` refuse an empty title or slug.
- `read_assets` answers `file` (the path to link) instead of the misnamed
  `markdown`; `read_wiki` reports features that are off as `false`; search
  hits leave out `kind` for plain pages and `offset` when it is 0.
- `tools/list` is about 28% smaller (23.4 KB to 16.8 KB, about 4,200 tokens):
  no `$schema`, `execution` or default-valued hints, shorter parameter
  descriptions.
- Dependencies: `@modelcontextprotocol/sdk` 1.32.2, `zod` 4.6.7 and `vitest`
  5.1.1, fixing the advisories `npm audit` reported.

## 1.0.0 — 2026-11-19

- First release, tested against LeafWiki v0.14.2: 39 tools (20 read, 17 write,
  2 delete) covering pages, tree, search, tags, properties, links, revisions,
  favorites, assets and link refactoring.
- Signs in with a personal account (`LEAFWIKI_USERNAME`, `LEAFWIKI_PASSWORD`),
  refreshes the session, and signs in again after a 401.
- `BURROW_READ_ONLY=true` registers only the read tools.
