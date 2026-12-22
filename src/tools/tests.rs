use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::*;
use crate::config::Config;
use crate::http::{Body, Request, Response, Transport, system_clock};

fn config() -> Config {
    Config {
        base_url: "https://wiki.test".into(),
        username: String::new(),
        password: String::new(),
        read_only: false,
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Sent {
    method: &'static str,
    path: String,
    body: Value,
}

/// A wiki without sign-in that knows one page; `sent` keeps every change burrow made.
#[derive(Clone, Default)]
struct FakeWiki {
    sent: Arc<Mutex<Vec<Sent>>>,
    /// Every GET path, in order.
    gets: Arc<Mutex<Vec<String>>>,
    /// How many saves of p1 still fail with `page_version_conflict`.
    conflicts: Arc<Mutex<u32>>,
    /// Content of p1, when it differs from the default.
    content: Arc<Mutex<Option<String>>>,
}

fn page() -> Value {
    json!({ "id": "p1", "title": "Deploy", "slug": "deploy", "path": "deploy", "version": "v1", "position": 0, "kind": "page", "children": null, "content": "# Deploy\n\nooo\n", "tags": null, "properties": { "owner": "ed" } })
}

impl Transport for FakeWiki {
    fn send(&self, request: Request) -> BoxFuture<'_, Result<Response, String>> {
        Box::pin(async move {
            let path = url::Url::parse(&request.url).unwrap().path().to_string();
            let method = request.method.as_str();
            if method == "GET" {
                self.gets.lock().unwrap().push(path.clone());
            }
            if method != "GET" {
                let body = match &request.body {
                    Body::Json(text) => serde_json::from_str(text).unwrap(),
                    Body::File { name, bytes } => json!({ "file": name, "bytes": bytes }),
                    Body::Empty => Value::Null,
                };
                self.sent.lock().unwrap().push(Sent {
                    method,
                    path: path.clone(),
                    body,
                });
            }
            let ok = |body: Value| Response {
                status: 200,
                body: Ok(body.to_string()),
                ..Response::default()
            };
            Ok(match (method, path.as_str()) {
                ("GET", "/api/config") => ok(json!({ "authDisabled": true })),
                ("GET", "/api/tree") => {
                    let mut child = page();
                    child.as_object_mut().unwrap().remove("content");
                    ok(
                        json!({ "id": "root", "title": "", "slug": "", "path": "", "version": "", "position": 0, "kind": "section", "children": [child] }),
                    )
                }
                ("GET", "/api/pages/p1") => {
                    let mut p = page();
                    if let Some(content) = self.content.lock().unwrap().clone() {
                        p["content"] = json!(content);
                    }
                    ok(p)
                }
                ("GET", "/api/pages/p1/revisions/r1") => ok(json!({
                    "revision": { "id": "r1", "type": "content_update" },
                    "content": self.content.lock().unwrap().clone().unwrap_or_default(),
                })),
                ("GET", "/api/pages/by-path") if request.url.ends_with("path=deploy") => ok(page()),
                ("PUT", "/api/pages/p1") if *self.conflicts.lock().unwrap() > 0 => {
                    *self.conflicts.lock().unwrap() -= 1;
                    Response {
                        status: 409,
                        body: Ok(json!({ "error": { "code": "page_version_conflict", "message": "Page was changed by another request" } }).to_string()),
                        ..Response::default()
                    }
                }
                ("PUT", "/api/pages/p1") => {
                    let mut saved = page();
                    saved["version"] = json!("v2");
                    ok(saved)
                }
                ("POST", "/api/pages/p1/assets") => ok(json!({ "file": "/assets/p1/a.png" })),
                _ => Response {
                    status: 404,
                    body: Ok("Page not found".into()),
                    ..Response::default()
                },
            })
        })
    }
}

fn connect(wiki: &FakeWiki) -> (Ctx, Vec<Tool>) {
    (
        context(
            config(),
            Box::new(wiki.clone()),
            Arc::new(|_| {}),
            system_clock(),
        ),
        tools_for(false),
    )
}

#[tokio::test]
async fn read_tree_under_slash_lists_the_whole_wiki() {
    let (ctx, tools) = connect(&FakeWiki::default());
    let r = call(&ctx, &tools, "read_tree", &json!({ "under": "/" })).await;
    assert_eq!(
        r,
        ToolResult {
            text: "- Deploy (deploy) id=p1".into(),
            is_error: false
        }
    );
}

#[tokio::test]
async fn write_properties_with_nothing_to_set_or_remove_sends_nothing() {
    let wiki = FakeWiki::default();
    let (ctx, tools) = connect(&wiki);
    let r = call(
        &ctx,
        &tools,
        "write_properties",
        &json!({ "page": "p1", "set": {} }),
    )
    .await;
    assert!(r.is_error && r.text.starts_with("Not sent"), "{r:?}");
    assert!(wiki.sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn write_properties_keeps_the_others_and_removes_what_was_asked() {
    let wiki = FakeWiki::default();
    let (ctx, tools) = connect(&wiki);
    let r = call(
        &ctx,
        &tools,
        "write_properties",
        &json!({ "page": "p1", "set": { "team": "core" }, "remove": ["nope"] }),
    )
    .await;
    assert!(!r.is_error, "{r:?}");
    let sent = wiki.sent.lock().unwrap();
    assert_eq!(
        sent[0].body["properties"],
        json!({ "owner": "ed", "team": "core" })
    );
    assert_eq!(sent[0].body["version"], json!("v1"));
    assert_eq!(sent[0].body["tags"], json!([]));
}

#[tokio::test]
async fn write_upload_asset_takes_a_data_url_and_refuses_what_is_not_base64() {
    let wiki = FakeWiki::default();
    let (ctx, tools) = connect(&wiki);
    let bytes = [0x89u8, 0x50, 0x4e, 0x47, 0, 255];
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    let r = call(&ctx, &tools, "write_upload_asset", &json!({ "page": "p1", "filename": "a.png", "base64": format!("data:image/png;base64,{encoded}") })).await;
    assert!(!r.is_error, "{r:?}");
    assert_eq!(
        serde_json::from_str::<Value>(&r.text).unwrap()["markdown"],
        json!("![a.png](/assets/p1/a.png)")
    );
    assert_eq!(
        *wiki.sent.lock().unwrap(),
        vec![Sent {
            method: "POST",
            path: "/api/pages/p1/assets".into(),
            body: json!({ "file": "a.png", "bytes": bytes })
        }]
    );

    let bad = call(
        &ctx,
        &tools,
        "write_upload_asset",
        &json!({ "page": "p1", "filename": "a.png", "base64": "this is not base64!" }),
    )
    .await;
    assert!(
        bad.is_error && bad.text.starts_with("Not sent: ") && bad.text.contains("base64"),
        "{bad:?}"
    );
    assert_eq!(wiki.sent.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn write_edit_text_refuses_a_passage_that_occurs_twice_even_overlapping() {
    let wiki = FakeWiki::default();
    let (ctx, tools) = connect(&wiki);
    // "ooo" holds "oo" twice, overlapping, as indexOf counts it; "ep" occurs once.
    let twice = call(
        &ctx,
        &tools,
        "write_edit_text",
        &json!({ "page": "p1", "version": "v1", "find": "oo", "replace": "x" }),
    )
    .await;
    assert!(twice.text.contains("more than once"), "{twice:?}");
    let stale = call(
        &ctx,
        &tools,
        "write_edit_text",
        &json!({ "page": "p1", "version": "v0", "find": "ep", "replace": "x" }),
    )
    .await;
    assert!(stale.text.contains("changed since your read"), "{stale:?}");
    let once = call(
        &ctx,
        &tools,
        "write_edit_text",
        &json!({ "page": "p1", "version": "v1", "find": "ep", "replace": "x" }),
    )
    .await;
    assert!(!once.is_error, "{once:?}");
    assert_eq!(
        wiki.sent.lock().unwrap()[0].body["content"],
        json!("# Dxloy\n\nooo\n")
    );
}

#[tokio::test]
async fn read_page_is_compact_and_omits_content_on_request() {
    let (ctx, tools) = connect(&FakeWiki::default());
    let full = call(&ctx, &tools, "read_page", &json!({ "page": " p1 " })).await;
    assert_eq!(
        full.text,
        r##"{"id":"p1","path":"deploy","title":"Deploy","kind":"page","version":"v1","properties":{"owner":"ed"},"content":"# Deploy\n\nooo\n"}"##
    );
    let bare = call(
        &ctx,
        &tools,
        "read_page",
        &json!({ "page": "p1", "content": false }),
    )
    .await;
    assert!(!bare.text.contains("content"));
    let missing = call(&ctx, &tools, "read_page", &json!({ "page": "nope" })).await;
    assert_eq!(
        missing.text,
        "Page \"nope\" not found or not readable\nLeafWiki: No page has the id or path \"nope\"\nstatus: 404\nrequest: GET /api/pages/by-path"
    );
}

#[test]
fn read_only_exposes_exactly_the_read_tools() {
    let names: Vec<&str> = tools_for(false).iter().map(|t| t.name).collect();
    let read: Vec<&str> = names
        .iter()
        .copied()
        .filter(|n| n.starts_with("read_"))
        .collect();
    assert_eq!(
        tools_for(true).iter().map(|t| t.name).collect::<Vec<_>>(),
        read
    );
}

/// The tool list as released (captured from 1.1.0): tool order, names, descriptions, schemas
/// and hints are a contract with the Mamami plugin's approval rules and with every model
/// prompt. A change here is deliberate: update `tests/golden/` with it.
#[test]
fn lists_the_released_tools() {
    for (read_only, golden) in [
        (false, include_str!("../../tests/golden/tools.json")),
        (
            true,
            include_str!("../../tests/golden/tools-read-only.json"),
        ),
    ] {
        let expected: Value = serde_json::from_str(golden).unwrap();
        let actual = list(&tools_for(read_only));
        let (expected, actual) = (
            expected["tools"].as_array().unwrap(),
            actual["tools"].as_array().unwrap(),
        );
        assert_eq!(actual.len(), expected.len());
        // As text, so key order counts too (map equality ignores it).
        for (a, e) in actual.iter().zip(expected) {
            assert_eq!(a.to_string(), e.to_string(), "{}", e["name"]);
        }
    }
}

#[tokio::test]
async fn refuses_invalid_arguments_and_unknown_tools() {
    let (ctx, tools) = connect(&FakeWiki::default());
    let refused = call(
        &ctx,
        &tools,
        "write_move",
        &json!({ "page": "p", "parent": "q", "position": -1 }),
    )
    .await;
    assert!(
        refused.is_error
            && refused
                .text
                .contains("Too small: expected number to be >=0 at position"),
        "{refused:?}"
    );
    let unknown = call(&ctx, &tools, "nope", &json!({})).await;
    assert_eq!(
        unknown,
        ToolResult {
            text: "MCP error -32602: Tool nope not found".into(),
            is_error: true
        }
    );
}

#[test]
fn page_has_children_advice_follows_the_refused_request() {
    let refused = |request: &str| {
        let e = crate::http::WikiErr {
            status: 400,
            message: "Page has children, use recursive delete".into(),
            code: Some("page_has_children".into()),
            body: String::new(),
            request: Some(request.into()),
        };
        failure("Could not do it", Some(&e)).text
    };
    let delete = refused("DELETE /api/pages/p1?version=v1");
    assert!(
        delete.contains("pass recursive: true only if the user asked"),
        "{delete}"
    );
    // Converting a section has no recursive option: the advice is to move the children.
    let convert = refused("POST /api/pages/convert/p1");
    assert!(convert.contains("write_move"), "{convert}");
    assert!(!convert.contains("recursive: true"), "{convert}");
}

#[tokio::test]
async fn merge_writes_read_the_page_again_after_a_concurrent_edit() {
    for (tool, args, field) in [
        (
            "write_append",
            json!({ "page": "p1", "text": "more" }),
            "content",
        ),
        ("write_tags", json!({ "page": "p1", "add": ["x"] }), "tags"),
        (
            "write_properties",
            json!({ "page": "p1", "set": { "a": "b" } }),
            "properties",
        ),
    ] {
        let wiki = FakeWiki::default();
        *wiki.conflicts.lock().unwrap() = 1;
        let (ctx, tools) = connect(&wiki);
        let r = call(&ctx, &tools, tool, &args).await;
        assert!(!r.is_error, "{tool}: {r:?}");
        let sent = wiki.sent.lock().unwrap();
        assert_eq!(sent.len(), 2, "{tool}: one refused save, one repeated");
        assert_eq!(sent[0].body[field], sent[1].body[field], "{tool}");
    }

    // A page that keeps changing ends in LeafWiki's error after a few attempts.
    let wiki = FakeWiki::default();
    *wiki.conflicts.lock().unwrap() = 100;
    let (ctx, tools) = connect(&wiki);
    let r = call(
        &ctx,
        &tools,
        "write_append",
        &json!({ "page": "p1", "text": "more" }),
    )
    .await;
    assert!(
        r.is_error && r.text.contains("page_version_conflict"),
        "{r:?}"
    );
    assert_eq!(wiki.sent.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn write_edit_text_matches_a_page_with_windows_line_endings() {
    let wiki = FakeWiki::default();
    *wiki.content.lock().unwrap() = Some("# Deploy\r\n\r\nstep one\r\nstep two\r\n".into());
    let (ctx, tools) = connect(&wiki);
    let r = call(
        &ctx,
        &tools,
        "write_edit_text",
        &json!({ "page": "p1", "version": "v1", "find": "step one\nstep two", "replace": "first\nsecond" }),
    )
    .await;
    assert!(!r.is_error, "{r:?}");
    assert_eq!(
        wiki.sent.lock().unwrap()[0].body["content"],
        json!("# Deploy\r\n\r\nfirst\r\nsecond\r\n")
    );
}

#[tokio::test]
async fn write_upload_asset_escapes_the_name_in_the_markdown_link() {
    let wiki = FakeWiki::default();
    let (ctx, tools) = connect(&wiki);
    let r = call(
        &ctx,
        &tools,
        "write_upload_asset",
        &json!({ "page": "p1", "filename": "plan [v1].png", "base64": "AAEC" }),
    )
    .await;
    assert!(!r.is_error, "{r:?}");
    assert_eq!(
        serde_json::from_str::<Value>(&r.text).unwrap()["markdown"],
        json!("![plan \\[v1\\].png](/assets/p1/a.png)")
    );
}

#[tokio::test]
async fn a_slug_is_looked_up_by_path_first_and_an_id_with_capitals_by_id_first() {
    let wiki = FakeWiki::default();
    let (ctx, tools) = connect(&wiki);
    let r = call(&ctx, &tools, "read_page", &json!({ "page": "deploy" })).await;
    assert!(!r.is_error, "{r:?}");
    assert_eq!(
        *wiki.gets.lock().unwrap(),
        ["/api/config", "/api/pages/by-path"]
    );

    wiki.gets.lock().unwrap().clear();
    call(&ctx, &tools, "read_page", &json!({ "page": "Ab-1xYz_9" })).await;
    assert_eq!(
        *wiki.gets.lock().unwrap(),
        ["/api/pages/Ab-1xYz_9", "/api/pages/by-path"]
    );
}

#[tokio::test]
async fn read_tree_is_kept_briefly_and_dropped_by_every_change() {
    let wiki = FakeWiki::default();
    let (ctx, tools) = connect(&wiki);
    let tree_reads = || {
        wiki.gets
            .lock()
            .unwrap()
            .iter()
            .filter(|p| *p == "/api/tree")
            .count()
    };
    let first = call(&ctx, &tools, "read_tree", &json!({})).await;
    let second = call(&ctx, &tools, "read_tree", &json!({ "depth": 1 })).await;
    assert_eq!(
        (first.is_error, second.is_error, tree_reads()),
        (false, false, 1)
    );
    let edit = call(
        &ctx,
        &tools,
        "write_tags",
        &json!({ "page": "p1", "add": ["a"] }),
    )
    .await;
    assert!(!edit.is_error, "{}", edit.text);
    call(&ctx, &tools, "read_tree", &json!({})).await;
    assert_eq!(tree_reads(), 2);
    // Tools that change things from the tree never trust the kept one.
    call(&ctx, &tools, "read_tree", &json!({})).await;
    assert_eq!(tree_reads(), 2);
    call(
        &ctx,
        &tools,
        "write_sort",
        &json!({ "parent": "/", "order": ["p1"] }),
    )
    .await;
    assert_eq!(tree_reads(), 3);
}

const HANDBOOK: &str =
    "# Guide\n\nhello\n\n## Setup\n\nsteps\n\n### Install\n\nrun it\n\n## Use\n\nuse it\n";

fn handbook() -> (FakeWiki, Ctx, Vec<Tool>) {
    let wiki = FakeWiki::default();
    *wiki.content.lock().unwrap() = Some(HANDBOOK.into());
    let (ctx, tools) = connect(&wiki);
    (wiki, ctx, tools)
}

#[tokio::test]
async fn read_page_outlines_and_reads_one_section() {
    let (_, ctx, tools) = handbook();
    let outline = call(
        &ctx,
        &tools,
        "read_page",
        &json!({ "page": "p1", "outline": true }),
    )
    .await;
    let out: Value = serde_json::from_str(&outline.text).unwrap();
    assert_eq!(
        out["outline"],
        "#1 Guide (0, 69)\n  #2 Setup (16, 38)\n    #3 Install (33, 21)\n  #4 Use (54, 15)"
    );
    assert_eq!(
        (out["length"].as_u64(), out["version"].as_str()),
        (Some(69), Some("v1"))
    );
    assert!(out.get("content").is_none());

    let setup = call(
        &ctx,
        &tools,
        "read_page",
        &json!({ "page": "p1", "section": "Guide > setup" }),
    )
    .await;
    let out: Value = serde_json::from_str(&setup.text).unwrap();
    assert_eq!(
        out["content"],
        "## Setup\n\nsteps\n\n### Install\n\nrun it\n\n"
    );
    assert_eq!(out["section"], "#2 Guide > Setup");
    assert!(out.get("chars").is_none());
}

#[tokio::test]
async fn read_page_cuts_long_content_and_says_how_to_continue() {
    let wiki = FakeWiki::default();
    *wiki.content.lock().unwrap() = Some("x".repeat(30_050));
    let (ctx, tools) = connect(&wiki);
    let first: Value = serde_json::from_str(
        &call(&ctx, &tools, "read_page", &json!({ "page": "p1" }))
            .await
            .text,
    )
    .unwrap();
    assert_eq!(first["content"].as_str().unwrap().len(), 30_000);
    assert_eq!(first["chars"], "0-30000 of 30050");
    assert!(first["more"].as_str().unwrap().contains("offset 30000"));
    let rest: Value = serde_json::from_str(
        &call(
            &ctx,
            &tools,
            "read_page",
            &json!({ "page": "p1", "offset": 30_000 }),
        )
        .await
        .text,
    )
    .unwrap();
    assert_eq!(rest["content"].as_str().unwrap().len(), 50);
    assert_eq!(rest["chars"], "30000-30050 of 30050");
    assert!(rest.get("more").is_none());
    let small: Value = serde_json::from_str(
        &call(
            &ctx,
            &tools,
            "read_page",
            &json!({ "page": "p1", "limit": 10, "offset": 5 }),
        )
        .await
        .text,
    )
    .unwrap();
    assert_eq!(small["content"], "xxxxxxxxxx");
    assert_eq!(small["chars"], "5-15 of 30050");
    let past = call(
        &ctx,
        &tools,
        "read_page",
        &json!({ "page": "p1", "offset": 40_000 }),
    )
    .await;
    assert!(
        past.is_error && past.text.contains("past the end"),
        "{}",
        past.text
    );
}

#[tokio::test]
async fn read_page_refuses_an_unknown_or_ambiguous_section_and_outline_with_a_range() {
    let wiki = FakeWiki::default();
    *wiki.content.lock().unwrap() = Some("# A\n\n## Same\n\n# B\n\n## Same\n".into());
    let (ctx, tools) = connect(&wiki);
    let r = call(
        &ctx,
        &tools,
        "read_page",
        &json!({ "page": "p1", "section": "same" }),
    )
    .await;
    assert!(r.is_error);
    assert!(
        r.text.contains("matches 2 sections")
            && r.text.contains("#2 A > Same")
            && r.text.contains("#4 B > Same"),
        "{}",
        r.text
    );
    let r = call(
        &ctx,
        &tools,
        "read_page",
        &json!({ "page": "p1", "section": "B > Same" }),
    )
    .await;
    assert!(r.text.contains("## Same"), "{}", r.text);
    let r = call(
        &ctx,
        &tools,
        "read_page",
        &json!({ "page": "p1", "outline": true, "offset": 1 }),
    )
    .await;
    assert!(
        r.is_error && r.text.contains("cannot be combined"),
        "{}",
        r.text
    );
}

#[tokio::test]
async fn read_revision_takes_a_section_and_a_range() {
    let (_, ctx, tools) = handbook();
    let r = call(
        &ctx,
        &tools,
        "read_revision",
        &json!({ "page": "p1", "revision": "r1", "section": "Use" }),
    )
    .await;
    let out: Value = serde_json::from_str(&r.text).unwrap();
    assert_eq!(out["content"], "## Use\n\nuse it\n");
    assert_eq!(out["id"], "r1");
    let r = call(
        &ctx,
        &tools,
        "read_revision",
        &json!({ "page": "p1", "revision": "r1", "limit": 7 }),
    )
    .await;
    let out: Value = serde_json::from_str(&r.text).unwrap();
    assert_eq!(
        (out["content"].as_str(), out["chars"].as_str()),
        (Some("# Guide"), Some("0-7 of 69"))
    );
    assert!(out["more"].as_str().unwrap().contains("offset 7"));
}

#[tokio::test]
async fn write_update_page_refuses_to_replace_a_page_longer_than_read_page_shows() {
    let wiki = FakeWiki::default();
    *wiki.content.lock().unwrap() = Some("x".repeat(30_001));
    let (ctx, tools) = connect(&wiki);
    let args = |extra: Value| {
        let mut a = json!({ "page": "p1", "version": "v1", "content": "short" });
        a.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        a
    };
    let r = call(&ctx, &tools, "write_update_page", &args(json!({}))).await;
    assert!(r.is_error);
    assert!(r.text.contains("write_edit_section"), "{}", r.text);
    assert!(r.text.contains("write_edit_text"), "{}", r.text);
    assert!(r.text.contains("whole"), "{}", r.text);
    assert!(wiki.sent.lock().unwrap().is_empty());

    // whole: false is no confirmation; changes that keep the content are not held back.
    let r = call(
        &ctx,
        &tools,
        "write_update_page",
        &args(json!({ "whole": false })),
    )
    .await;
    assert!(r.is_error);
    let r = call(
        &ctx,
        &tools,
        "write_update_page",
        &json!({ "page": "p1", "version": "v1", "title": "Renamed" }),
    )
    .await;
    assert!(!r.is_error, "{}", r.text);
    assert_eq!(wiki.sent.lock().unwrap().len(), 1);

    let r = call(
        &ctx,
        &tools,
        "write_update_page",
        &args(json!({ "whole": true })),
    )
    .await;
    assert!(!r.is_error, "{}", r.text);
    assert_eq!(wiki.sent.lock().unwrap()[1].body["content"], "short");

    // A page read_page shows whole needs no flag.
    *wiki.content.lock().unwrap() = Some("x".repeat(30_000));
    let r = call(&ctx, &tools, "write_update_page", &args(json!({}))).await;
    assert!(!r.is_error, "{}", r.text);
}

#[tokio::test]
async fn write_edit_section_changes_one_section_and_guards_the_version() {
    let (wiki, ctx, tools) = handbook();
    let args = |extra: Value| {
        let mut a = json!({ "page": "p1", "version": "v1", "section": "Setup" });
        a.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        a
    };
    let r = call(
        &ctx,
        &tools,
        "write_edit_section",
        &args(json!({ "mode": "replace", "text": "new steps" })),
    )
    .await;
    assert!(!r.is_error, "{}", r.text);
    let sent = wiki.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].body["content"],
        "# Guide\n\nhello\n\n## Setup\n\nnew steps\n\n## Use\n\nuse it\n"
    );
    assert_eq!(sent[0].body["version"], "v1");

    let r = call(
        &ctx,
        &tools,
        "write_edit_section",
        &args(json!({ "mode": "append", "text": "more" })),
    )
    .await;
    assert!(!r.is_error);
    assert_eq!(
        wiki.sent.lock().unwrap()[1].body["content"],
        "# Guide\n\nhello\n\n## Setup\n\nsteps\n\n### Install\n\nrun it\n\nmore\n\n## Use\n\nuse it\n"
    );

    let r = call(
        &ctx,
        &tools,
        "write_edit_section",
        &args(json!({ "mode": "prepend", "text": "first", "section": "#4" })),
    )
    .await;
    assert!(!r.is_error);
    assert!(
        wiki.sent.lock().unwrap()[2].body["content"]
            .as_str()
            .unwrap()
            .ends_with("## Use\n\nfirst\n\nuse it\n")
    );

    let stale = call(
        &ctx,
        &tools,
        "write_edit_section",
        &args(json!({ "mode": "replace", "text": "x", "version": "v0" })),
    )
    .await;
    assert!(
        stale.is_error && stale.text.contains("changed since your read"),
        "{}",
        stale.text
    );
    let none = call(
        &ctx,
        &tools,
        "write_edit_section",
        &args(json!({ "mode": "replace", "text": "x", "section": "Nope" })),
    )
    .await;
    assert!(
        none.is_error && none.text.contains("#2 Guide > Setup"),
        "{}",
        none.text
    );
    let empty = call(
        &ctx,
        &tools,
        "write_edit_section",
        &args(json!({ "mode": "append", "text": " " })),
    )
    .await;
    assert!(empty.is_error);
    assert_eq!(wiki.sent.lock().unwrap().len(), 3, "refusals send nothing");
}

#[tokio::test]
async fn write_edit_section_refuses_an_ambiguous_heading_with_the_candidates() {
    let wiki = FakeWiki::default();
    *wiki.content.lock().unwrap() = Some("# A\n\n## Same\n\n# B\n\n## Same\n".into());
    let (ctx, tools) = connect(&wiki);
    let r = call(&ctx, &tools, "write_edit_section", &json!({ "page": "p1", "version": "v1", "section": "Same", "mode": "replace", "text": "x" })).await;
    assert!(
        r.is_error && r.text.contains("#2 A > Same") && r.text.contains("#4 B > Same"),
        "{}",
        r.text
    );
    assert!(wiki.sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn changing_tools_refuse_unknown_arguments_and_reading_tools_drop_them() {
    let wiki = FakeWiki::default();
    let (ctx, tools) = connect(&wiki);
    let r = call(
        &ctx,
        &tools,
        "write_update_page",
        &json!({ "page": "p1", "version": "v1", "section": "Setup", "content": "x" }),
    )
    .await;
    assert!(r.is_error, "{}", r.text);
    assert!(
        r.text.contains("unknown argument \"section\"") && r.text.contains("write_edit_section"),
        "{}",
        r.text
    );
    let r = call(
        &ctx,
        &tools,
        "delete_page",
        &json!({ "page": "p1", "version": "v1", "force": true }),
    )
    .await;
    assert!(
        r.is_error && r.text.contains("unknown argument \"force\""),
        "{}",
        r.text
    );
    assert!(wiki.sent.lock().unwrap().is_empty());
    let r = call(
        &ctx,
        &tools,
        "read_page",
        &json!({ "page": "p1", "extra": 1 }),
    )
    .await;
    assert!(!r.is_error, "{}", r.text);
}

#[tokio::test]
async fn write_edit_section_replaces_a_section_longer_than_read_page_shows_only_with_whole() {
    let wiki = FakeWiki::default();
    *wiki.content.lock().unwrap() = Some(format!("# Guide\n\n{}\n", "x".repeat(40_000)));
    let (ctx, tools) = connect(&wiki);
    let args = |mode: &str, whole: Option<bool>| {
        let mut a = json!({ "page": "p1", "version": "v1", "section": "#1", "mode": mode, "text": "short" });
        if let Some(whole) = whole {
            a["whole"] = json!(whole);
        }
        a
    };
    for whole in [None, Some(false)] {
        let r = call(&ctx, &tools, "write_edit_section", &args("replace", whole)).await;
        assert!(r.is_error && r.text.contains("whole"), "{}", r.text);
    }
    assert!(wiki.sent.lock().unwrap().is_empty());
    for (mode, whole) in [("replace", Some(true)), ("append", None), ("prepend", None)] {
        let r = call(&ctx, &tools, "write_edit_section", &args(mode, whole)).await;
        assert!(!r.is_error, "{}", r.text);
    }
    assert_eq!(wiki.sent.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn an_empty_parent_renames_instead_of_moving_to_the_top_level() {
    for name in ["write_refactor", "read_refactor_preview"] {
        let wiki = FakeWiki::default();
        let (ctx, tools) = connect(&wiki);
        let mut args = json!({ "page": "p1", "title": "New title", "parent": "" });
        if name == "write_refactor" {
            args["version"] = json!("v1");
        }
        call(&ctx, &tools, name, &args).await;
        let sent = wiki.sent.lock().unwrap().clone();
        assert_eq!(sent.len(), 1, "{name}");
        assert_eq!(sent[0].body["kind"], "rename", "{name}");
        assert_eq!(sent[0].body.get("parentId"), None, "{name}");
    }
}
