# burrow 🦊

[![CI](https://github.com/RedFoxxo/burrow/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/RedFoxxo/burrow/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/RedFoxxo/burrow)](https://github.com/RedFoxxo/burrow/releases/latest)
[![MCP Registry](https://img.shields.io/badge/MCP_Registry-io.github.RedFoxxo%2Fburrow-blue)](https://registry.modelcontextprotocol.io/v0/servers?search=io.github.RedFoxxo/burrow)
[![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20macOS%20%7C%20Windows-lightgrey)](#-install)
[![License: MIT](https://img.shields.io/github/license/RedFoxxo/burrow)](LICENSE)

[![burrow MCP server](https://glama.ai/mcp/servers/RedFoxxo/burrow/badges/card.svg)](https://glama.ai/mcp/servers/RedFoxxo/burrow)

An MCP server for [LeafWiki](https://github.com/perber/leafwiki): your AI
assistant reads, searches, writes and organizes wiki pages, signed in with your
own LeafWiki account.

Tested against LeafWiki **v0.15.2**. Releases are listed in
[CHANGELOG.md](CHANGELOG.md).

## ✨ Why burrow

- 🪶 **One small program.** No Node.js or other runtime; about 8 MB of memory
  while it runs.
- 👤 **Your account, your name.** burrow signs in as you, so every change shows
  up under your name with your permissions.
- 🛡️ **No lost updates.** It never overwrites a change someone else made since
  your last read; the answer says who changed the page.
- 🧭 **Pages by path or id.** `docs/runbooks/deploy` works as well as an id, and
  missing parent pages can be created in one call.
- 🔐 **Simple permissions.** Every tool name starts with its tier (`read_`,
  `write_`, `delete_`), so one rule per tier covers them all; a read-only mode
  hides the rest.

## 🚀 Quick start

1. 👤 **Have a LeafWiki account** that signs in with a username and password
   alone (no two-factor codes). Export them in your shell profile:
   `export LEAFWIKI_USERNAME=...` and `export LEAFWIKI_PASSWORD=...`
2. 📦 **Install burrow:** Linux and macOS
   `curl -fsSL https://raw.githubusercontent.com/RedFoxxo/burrow/main/install.sh | sh`,
   Windows (PowerShell)
   `irm https://raw.githubusercontent.com/RedFoxxo/burrow/main/install.ps1 | iex`.
3. 🔌 **Connect your client:** for Claude Code, run the command under
   [Claude Code](#claude-code) with your wiki's URL. Other clients are listed
   under [Connect your client](#-connect-your-client).

Then ask your assistant "what's in the wiki about deployments?".

A viewer account can use only the `read_` tools; changing pages needs an editor
or admin.

## 📦 Install

| Way | For |
|---|---|
| [Install script](#install-script) | Linux, macOS, Windows: the usual way |
| [Claude Desktop bundle](#claude-desktop) | Claude Desktop, nothing else to install |
| [By hand](#by-hand) | Downloading the file yourself |
| [From source](#from-source-or-docker) | Rust users, or a Docker image |

### Install script

```sh
# Linux and macOS
curl -fsSL https://raw.githubusercontent.com/RedFoxxo/burrow/main/install.sh | sh
```

```powershell
# Windows, in PowerShell
irm https://raw.githubusercontent.com/RedFoxxo/burrow/main/install.ps1 | iex
```

The script downloads the file for your system from the
[latest release](https://github.com/RedFoxxo/burrow/releases/latest), checks
it against the release's `SHA256SUMS`, and installs `burrow` in `~/.local/bin`
(Windows: `%LOCALAPPDATA%\Programs\burrow`). If that folder isn't on your
`PATH`, it adds it: to `~/.profile` (and `~/.zprofile` on macOS), or to your
user `PATH` on Windows. Log out and back in (Windows: open a new terminal),
then check with `burrow --version`.

🔄 **Update:** run the same line again.

⚙️ **Options**, set for the script:

| Variable | Effect |
|---|---|
| `BURROW_VERSION` | Install a given release, e.g. `BURROW_VERSION=2.2.0` |
| `BURROW_INSTALL_DIR` | Install into another folder |
| `BURROW_NO_MODIFY_PATH=1` | Leave your `PATH` alone |

For example `curl -fsSL …/install.sh | BURROW_VERSION=2.2.0 sh`, or in
PowerShell `$env:BURROW_VERSION = '2.2.0'` before `irm … | iex`.

### Claude Desktop

Download `burrow.mcpb` from the
[latest release](https://github.com/RedFoxxo/burrow/releases/latest) and open
it, or drag it into **Settings → Extensions**. Claude Desktop asks for the wiki
URL, your username and your password (kept in the system's secure storage), and
runs burrow from the bundle.

### By hand

Download the file for your system from the
[latest release](https://github.com/RedFoxxo/burrow/releases/latest) into a
folder on your `PATH` and rename it to `burrow` (`burrow.exe` on Windows):

| System | File |
|---|---|
| 🐧 Linux x64 | `burrow-linux-x64` |
| 🐧 Linux arm64 | `burrow-linux-arm64` |
| 🍎 macOS, Apple silicon | `burrow-macos-arm64` |
| 🍎 macOS, Intel | `burrow-macos-x64` |
| 🪟 Windows x64, also Windows on ARM | `burrow-windows-x64.exe` |

On Linux and macOS, make it executable: `chmod +x burrow`. On macOS, a file
downloaded with a browser also needs `xattr -d com.apple.quarantine burrow`
once.

### Checking a download

Every release binary and `burrow.mcpb` carries a GitHub provenance
attestation, which proves the file was built by this repository's release
workflow. With the [GitHub CLI](https://cli.github.com/):

```sh
gh attestation verify burrow-linux-x64 --repo RedFoxxo/burrow
```

The install scripts check the download against the release's `SHA256SUMS`.
That catches a corrupted download, not a tampered release: verify the
attestation if you need that.

### From source or Docker

- 🦀 With Rust: `cargo install burrow-mcp --locked` (the crate is `burrow-mcp`;
  the program is `burrow`), or
  `cargo install --git https://github.com/RedFoxxo/burrow --tag v2.2.0 --locked`.
- 🐳 Docker: `docker build -t burrow .` in a clone, then
  `docker run -i --rm -e LEAFWIKI_URL -e LEAFWIKI_USERNAME -e LEAFWIKI_PASSWORD burrow`.

## ⚙️ Settings

burrow reads its settings from environment variables, which your MCP client
passes to it:

| Variable | Required | Purpose |
|---|---|---|
| `LEAFWIKI_URL` | ✅ | Wiki root, e.g. `https://wiki.example.com` (a base path like `/wiki` is fine, no `/api`). `https` only, except for `localhost`, `127.0.0.1` and `[::1]` |
| `LEAFWIKI_USERNAME` | when the wiki needs sign-in | Your LeafWiki username or email. Leave it out on a wiki with public access to read it anonymously |
| `LEAFWIKI_PASSWORD` | when the wiki needs sign-in | Its password. Never logged |
| `BURROW_READ_ONLY` | | `true` registers only the `read_` tools (default `false`) |

🔒 Keep the password out of config files: export `LEAFWIKI_USERNAME` and
`LEAFWIKI_PASSWORD` in your shell profile and let the client pass them through,
as the examples below do.

🔑 **How burrow signs in:**

- It signs in on the first tool call and keeps the session alive the way the
  web app does.
- It sends your password and session cookies only to `LEAFWIKI_URL` and never
  follows a redirect.
- If LeafWiki rejects the password, burrow stops trying until it is restarted,
  so it never runs into LeafWiki's protection against repeated wrong passwords
  (a slowdown of up to 15 minutes; older versions locked the account).

## 🔌 Connect your client

### Claude Code

Register burrow once for all your projects. `${LEAFWIKI_USERNAME}` and
`${LEAFWIKI_PASSWORD}` are read from your environment when the server starts,
so the password isn't stored in the config:

```sh
claude mcp add-json burrow --scope user '{
  "type": "stdio",
  "command": "burrow",
  "env": {
    "LEAFWIKI_URL": "https://wiki.example.com",
    "LEAFWIKI_USERNAME": "${LEAFWIKI_USERNAME}",
    "LEAFWIKI_PASSWORD": "${LEAFWIKI_PASSWORD}"
  }
}'
```

Then add the [permission rules](#-permission-tiers) to `~/.claude/settings.json`:

```json
{
  "permissions": {
    "allow": ["mcp__burrow__read_*"],
    "ask": ["mcp__burrow__write_*", "mcp__burrow__delete_*"]
  }
}
```

The server name must be `burrow` for these rules to match (Claude Code names
tools `mcp__<server>__<tool>`). Check the connection with
`claude mcp get burrow`, or `/mcp` inside a session.

### opencode

Add the server and the permission rules to `opencode.json` (global:
`~/.config/opencode/opencode.json`):

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "servers": {
      "burrow": {
        "type": "local",
        "command": ["burrow"],
        "environment": {
          "LEAFWIKI_URL": "https://wiki.example.com",
          "LEAFWIKI_USERNAME": "{env:LEAFWIKI_USERNAME}",
          "LEAFWIKI_PASSWORD": "{env:LEAFWIKI_PASSWORD}"
        }
      }
    }
  },
  "permissions": [
    { "action": "burrow_read_*", "resource": "*", "effect": "allow" },
    { "action": "burrow_write_*", "resource": "*", "effect": "ask" },
    { "action": "burrow_delete_*", "resource": "*", "effect": "ask" }
  ]
}
```

The server name must be `burrow` for these rules to match (opencode names tools
`<server>_<tool>`, e.g. `burrow_read_page`). Restart opencode after changing the
file; `opencode mcp list` shows whether it connected.

### Other MCP clients

Any client that starts local (stdio) servers works. Most accept an
`mcpServers` block like this one (Cursor, Claude Desktop without the bundle, ...):

```json
{
  "mcpServers": {
    "burrow": {
      "command": "burrow",
      "env": {
        "LEAFWIKI_URL": "https://wiki.example.com",
        "LEAFWIKI_USERNAME": "your-username",
        "LEAFWIKI_PASSWORD": "your-password"
      }
    }
  }
}
```

If the client can't find `burrow` (some desktop apps don't see your shell's
`PATH`), give the full path instead, e.g.
`"C:\\Users\\you\\AppData\\Local\\Programs\\burrow\\burrow.exe"` on Windows.
Then map the three [tiers](#-permission-tiers) to the client's permission system.

## 🧰 Tools

Pages are named by id or by path (`docs/runbooks/deploy`).

### 🔐 Permission tiers

Every tool name starts with its tier, so one rule per tier covers every tool,
including ones added later. Every tool also carries MCP annotations: reads are
marked read-only, deletions destructive.

| Tier | What it does | Suggested rule |
|---|---|---|
| 🟢 `read_` | Reads only | allow |
| 🟡 `write_` | Creates, changes, moves and copies pages and files | ask |
| 🟠 `delete_` | Deletes pages and files | ask |

### 📚 Tool list

Your client sends every listed tool to the model with each request:

| Setup | Tools | Cost per request |
|---|---|---|
| Default | 40 | about 5,600 tokens |
| `BURROW_READ_ONLY=true` | 20 (reads only) | about 2,400 tokens |

<details>
<summary>🟢 <b>read</b> (20)</summary>

`read_wiki`, `read_tree`, `read_page`, `read_lookup_path`, `read_find_title`,
`read_search`, `read_search_status`, `read_tags`, `read_pages_by_tags`,
`read_properties`, `read_pages_by_property`, `read_links`,
`read_broken_links` (admins only), `read_revisions`, `read_revision`,
`read_compare_revisions`, `read_favorites`, `read_assets`, `read_slug`,
`read_refactor_preview`

</details>

<details>
<summary>🟡 <b>write</b> (18)</summary>

`write_create_page`, `write_ensure_path`, `write_update_page`,
`write_edit_text`, `write_edit_section`, `write_append`, `write_tags`,
`write_properties`,
`write_move`, `write_sort`, `write_pin`, `write_favorite`, `write_convert`,
`write_copy`, `write_refactor`, `write_restore_revision`,
`write_upload_asset`, `write_rename_asset`

</details>

<details>
<summary>🟠 <b>delete</b> (2)</summary>

`delete_page`, `delete_asset`

</details>

### 📖 Long pages

`read_page` answers at most 30,000 characters of content and then says how to
continue, so one big handbook page cannot flood the conversation:

- `outline: true` lists the headings as `#n Title (offset, length)`, indented
  by level, with the page's total length and its `version`.
- `section` reads one section, its subsections included. Name it by heading
  text (`Install`), a path (`Setup > Install`, case ignored) or its `#n` from the
  outline. A heading that matches several sections is refused with the
  candidates.
- `offset` and `limit` (characters) read any text in parts, a page without
  useful headings too. A cut-off answer carries `chars` (`0-30000 of 85123`)
  and `more` (`Continue with offset 30000 …`).
- `read_revision` takes `section`, `offset` and `limit` the same way.
- `write_edit_section` replaces, appends to or prepends to one section by the
  same names, with the page's `version`. `replace` keeps the heading line and
  swaps everything under it; `append` goes after the subsections.
- `write_update_page` refuses to replace `content` of a page longer than 30,000
  characters (what `read_page` shows at once), because sending back a cut-off
  read would delete the rest. Use `write_edit_section` or `write_edit_text`, or
  read the whole page in parts and pass `whole: true`. Changes without
  `content` (title, tags, properties) are not affected.
- `write_edit_section` with `replace` likewise refuses a section longer than
  30,000 characters unless `whole: true`; `append` and `prepend` are not
  affected.

Only `#` headings count (not underlined ones), and not inside code or HTML blocks.
`read_tree` keeps the tree for 10 seconds; any change burrow makes drops it.

### 📏 Rules burrow enforces

- 🛡️ **No lost updates.** `write_update_page`, `write_edit_text`,
  `write_edit_section`, `write_refactor` and `delete_page` need the `version` from your last read. If
  someone changed the page since, nothing is sent and the answer says who
  changed it. The other write tools change the latest version, and only the
  part they name: tags, properties and appended text merge with what is there,
  and merge again once if someone saves in between. `write_restore_revision`
  takes an optional `version` and answers with the `previousVersion` it
  replaced.
- 🗑️ **No surprise deletes.** `delete_page` refuses a page with children
  unless `recursive: true`, and then lists the pages that went with it
  (`alsoDeleted`).
- 📎 **No local files.** `write_upload_asset` takes base64 data (a `data:` URL
  is fine); burrow never reads your disk.

## ⚠️ Limitations

- Accounts with two-factor codes (TOTP) can't sign in through burrow. LeafWiki's
  API keys are still experimental and not supported yet.
- Revision history and link refactoring are LeafWiki options
  (`--enable-revision`, `--enable-link-refactor`); `read_wiki` says which are
  on. Without them, the revision and refactor tools fail.
- `write_move` and `write_rename_asset` don't rewrite links to the old
  location; `write_refactor` does, for pages.
- Admin screens (users, backups, snapshots, branding, API keys, import) are
  left out on purpose.
- A change that gets no answer (timeout, dropped connection) may have been
  applied: burrow says so and never sends it twice by itself. Only reads are
  repeated, up to twice, after a short wait.
- 🔒 **Security notes.**
  - Page text was written by other people and is returned as it is: a page can
    contain instructions meant for your assistant. Keep `ask` rules on the
    `write_` and `delete_` tiers.
  - `BURROW_READ_ONLY` hides the write tools but does not limit the account.
    For a real boundary, sign in with a viewer account.
  - Since v0.15.1 LeafWiki allows `class` attributes in raw HTML in pages. An
    assistant that copies untrusted text into a page can add markup that
    covers the page for readers; review what it writes.
  - CI runs the real-wiki tests on Linux only; macOS and Windows run the unit
    tests.

## ⬆️ Upgrading from 1.x

burrow 1.x ran through `npx` from the npm package `@redfoxxo/burrow`, which
gets no new versions.

1. Install burrow as [above](#-install).
2. In your client's config, change `"command": "npx", "args": ["-y", "@redfoxxo/burrow@1"]`
   to `"command": "burrow"`.
3. Tools, settings and permission rules stay the same.

## 🛠️ Development

Building from source, running the tests and releasing are described in
[DEVELOPMENT.md](DEVELOPMENT.md).

## 📄 License

[MIT](LICENSE)
