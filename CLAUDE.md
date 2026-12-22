# CLAUDE.md

**burrow** is an MCP server for LeafWiki, written for Mamami. Goal: every
LeafWiki operation a non-admin editor can usefully do is a tool. Admin-only
screens (users, backups, snapshots, branding, API keys, import) are left out on
purpose.

## Architecture

- `src/http.rs`: the only code that talks to LeafWiki. Cookie session, CSRF,
  refresh, one repeat after a 401 (none when a sign-in finished meanwhile).
  Never follows redirects; a rejected password or TOTP account is remembered and
  not retried. A 403 "Invalid CSRF token" fetches `/config` and sends the call
  once more. GETs that failed for a moment (no answer, 429, 502-504) repeat up
  to twice with `Retry-After` or a jittered wait; changes are never repeated and
  say they may have been applied. A wiki with `publicAccess` and no account is
  read without cookies. Every outcome is a `Result`; never panic for HTTP
  failures. The `Transport` trait is the seam the tests replace.
- `src/wiki.rs`: one method per route. `resolve(ref)` takes an id or a path (a value
  without capitals tries the path first, anything else the id first; the other
  follows on a 404).
  Pages and tree nodes are typed (only the fields read); other answers stay JSON
  and keep LeafWiki's key order.
- `src/tools/{read,write,delete}.rs`: tools, grouped by tier. The name prefix is
  the approval contract (`read_` / `write_` / `delete_`); `tools_for` refuses a
  tool without one. Tool names, parameter names and env vars are a contract
  with the Mamami plugin (approval rules, skills): never rename them in 2.x.
- `src/schema.rs`: one parameter definition gives the JSON schema the model
  reads and the argument validation. The schema has no `$schema`, `execution`,
  default-valued hints or other noise: every byte there is model tokens on
  every request. `tests/golden/` pins the whole `tools/list`. `write_` and
  `delete_` tools refuse unknown arguments (`tools::call`); `read_` tools drop
  them.
- `src/mcp.rs`: the wiring to the shared `mcp-den` crate (library `den`), which speaks
  MCP over stdio: both eras (`initialize`, and per-request `_meta` versions with
  `server/discover`), concurrent `tools/call`, cancellation, panic safety, `ping`. burrow
  implements `den::Handler` over `tools::call`, builds `den::Server` with its name, version,
  tool list and instructions, and keeps the default `OnClose::Finish`. Tool failures stay
  `isError` results, as before.
- `src/sections.rs`: Markdown headings (ATX only, not inside code or HTML blocks, whose
  ranges `pulldown-cmark` gives), which
  heading a reference names (`#n`, text, or a `A > B` path; ambiguous ones are
  refused with candidates), the outline, character windows for
  `offset`/`limit`, and section edits. A section includes its subsections.
  `read_page` and `read_revision` cut content at 30,000 characters by default;
  `write_update_page` refuses new `content` for a longer page without `whole: true`,
  and `write_edit_section` refuses to replace a longer section without it.
  `Wiki::tree()` is cached for 10 s and dropped by every non-GET (a counter
  keeps a read that overlapped a change out of the cache); tools that change
  things use `tree_fresh()`.
- `src/format.rs`: answers stay short: compact JSON without empty fields, the
  tree as indented lines, search excerpts without `<b>`, revision diffs as
  unified lines.

## Stack

Rust (edition 2024, stable): `tokio` (one thread), `mcp-den` (the MCP layer), `reqwest` with rustls and
aws-lc-rs (post-quantum key exchange, X25519MLKEM768 first), `serde_json`, `regex`,
`pulldown-cmark` (no default features). No other runtime dependency. `tests/wiki/` runs
the built executable over stdio against a real LeafWiki (`cargo test --
--include-ignored`).

## LeafWiki API facts (v0.15.2)

There is no complete API description: `docs/api/swagger.json` on LeafWiki's
`main` covers 12 routes (health, broken links, links, properties, search, tags,
share links; no page, auth or write routes) and was absent from the v0.14.2
tag; at v0.15.2 it still covers the same 12. Routes come
from `internal/wiki/*/routes.go` at the tag; shapes from a running instance.

- **Sign-in**: `GET /api/config` sets the CSRF cookie and answers
  `authDisabled`. `POST /api/auth/login {identifier, password}` sets the access
  (15 min) and refresh (7 days) cookies and answers `accessTokenExpiresAt`
  (unix seconds), or `{requiresTotp, loginChallengeToken}` for TOTP accounts.
  `POST /api/auth/refresh-token` renews both (the refresh token rotates); 422
  without a refresh cookie. Cookies are `leafwiki_csrf`, `leafwiki_at`,
  `leafwiki_rt` over http and `__Host-`-prefixed over https.
- **Failed sign-ins**: since v0.15.0 there is no hard lockout. Wrong passwords
  slow down only that client (5 s, doubling up to 15 minutes), and a throttled
  login answers like a wrong password: 401 `auth_invalid_credentials`
  (`auth_account_locked` is gone). v0.14.2 locked the account for 15 minutes
  after 5 failures. Login is also rate-limited per client address.
- **Search** (v0.15.1): `GET /api/search` answers 400 `search_missing_query`
  for a whitespace-only `q` without tags (burrow refuses it before sending);
  grouped and column-filter queries such as `(foo) bar` or `content:bravo` work.
- **Public access** (`--public-access`): `/api/config` answers
  `publicAccess: true` and reads need no sign-in; writes answer 401 without one.
- **IDs** look like `Um0bnSmOg` (nine mixed-case characters), unlike slugs.
- **API keys** are experimental (`--enable-api-key-management`, as of v0.14.2):
  `Authorization: Bearer lw_…`, CSRF skipped, rights = role(user) ∩ role(key).
  burrow does not use them yet.
- **CSRF**: every non-GET under an authenticated route needs `X-CSRF-Token`
  equal to the CSRF cookie (also sent back in the `X-Csrf-Token` response
  header of config, login and refresh). Without it: 403
  `{"error":"Invalid CSRF token"}`.
- **Errors**: `{"error":"text"}`, `{"error":{"code","message","template"}}`, or
  plain text (`Page not found`). Codes seen: `page_version_conflict`,
  `page_has_children`, `auth_invalid_credentials`.
- **Versions**: every page has `version` (a timestamp string). `PUT /pages/:id`,
  move, pin, convert and `DELETE /pages/:id?version=` need the current one.
  `PUT /pages/:id` requires `title` and `slug` and replaces `tags` and
  `properties`, so burrow always sends the full page.
- **Create**: `POST /pages {parentId?, title, slug, kind}` makes a page whose
  content is `# Title\n`; content, tags and properties need a second `PUT`.
- **Paths** have no leading slash in pages and the tree, but by-title,
  revisions and broken links answer with one.
- **Top level**: move and refactor take `parentId: "root"`.
- **Slugs**: `^[a-zA-Z0-9]+(-[a-zA-Z0-9]+)*$`, some reserved (`users`,
  `login`, `settings`, ...); `internal/core/tree/slug_service.go`.
- **Revisions** (`--enable-revision`): list `{nextCursor, revisions}`; one
  revision `{revision, content, assets}`; compare answers both full snapshots
  plus `contentChanged` (burrow computes the diff). Without the option every
  revision route answers 404 `Page not found`.
- **Convert** answers 204 with no body. **Refactor** routes exist only with
  `--enable-link-refactor`.
- **Assets**: multipart field `file`; answers `/assets/<pageId>/<name>`
  (relative to the wiki root). Rename body uses `old_filename`/`new_filename`.
- **Roles**: viewers read; editors and admins write; `/links/broken` is admin-only.
