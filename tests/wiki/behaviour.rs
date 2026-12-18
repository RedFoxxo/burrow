//! Behaviour that needs a real LeafWiki but not the whole tool scenario: wikis with public
//! access, writers racing each other, and file names that are not URL-safe.

use std::thread;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;

use crate::client::Burrow;
use crate::leafwiki::{EDITOR, Wiki};
use crate::str_of;

#[test]
#[ignore = "starts a real LeafWiki, downloaded on the first run: cargo test -- --include-ignored"]
fn a_wiki_with_public_access_is_read_without_an_account() {
    let wiki = Wiki::start(&["--public-access"]);
    let mut ed = Burrow::connect(&wiki.url, Some(&EDITOR), &[]);
    ed.must(
        "write_create_page",
        json!({ "title": "Open", "content": "# Open\n\nfor everyone\n" }),
    );

    let mut guest = Burrow::connect(&wiki.url, None, &[]);
    let info = guest.must("read_wiki", json!({})).json();
    assert_eq!(info["publicAccess"], true);
    let page = guest.must("read_page", json!({ "page": "open" })).json();
    assert!(str_of(&page["content"]).contains("for everyone"));
    assert!(guest.must("read_tree", json!({})).text.contains("Open"));

    // Changing a page needs an account; that refusal must not break the reads that follow.
    let refused = guest.call("write_append", json!({ "page": "open", "text": "x" }));
    assert!(refused.is_error, "{}", refused.text);
    assert!(
        refused.text.contains("LEAFWIKI_USERNAME"),
        "no hint to sign in:\n{}",
        refused.text
    );
    guest.must("read_page", json!({ "page": "open" }));
}

#[test]
#[ignore = "starts a real LeafWiki, downloaded on the first run: cargo test -- --include-ignored"]
fn appends_from_two_sessions_at_once_all_land() {
    let wiki = Wiki::start(&[]);
    let mut ed = Burrow::connect(&wiki.url, Some(&EDITOR), &[]);
    let page = ed
        .must("write_create_page", json!({ "title": "Shared" }))
        .json();
    let id = str_of(&page["id"]).to_string();

    // Sign in one by one first: LeafWiki throttles many logins at once, which is not under test.
    let writers: Vec<_> = ["a", "b", "c", "d"]
        .into_iter()
        .map(|who| {
            let mut burrow = Burrow::connect(&wiki.url, Some(&EDITOR), &[]);
            burrow.must("read_page", json!({ "page": id, "content": false }));
            let id = id.clone();
            thread::spawn(move || {
                for n in 0..8 {
                    let text = format!("line {who}{n}");
                    let r = burrow.call("write_append", json!({ "page": id, "text": text }));
                    assert!(!r.is_error, "append {who}{n} failed:\n{}", r.text);
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let content = ed.must("read_page", json!({ "page": id })).json();
    for who in ["a", "b", "c", "d"] {
        for n in 0..8 {
            assert!(
                str_of(&content["content"]).contains(&format!("line {who}{n}")),
                "line {who}{n} was lost:\n{}",
                content["content"]
            );
        }
    }
}

#[test]
#[ignore = "starts a real LeafWiki, downloaded on the first run: cargo test -- --include-ignored"]
fn an_uploaded_file_with_spaces_and_brackets_gets_a_working_markdown_link() {
    let wiki = Wiki::start(&[]);
    let mut ed = Burrow::connect(&wiki.url, Some(&EDITOR), &[]);
    let page = ed
        .must("write_create_page", json!({ "title": "Files" }))
        .json();
    let up = ed
        .must(
            "write_upload_asset",
            json!({
                "page": page["id"],
                "filename": "my plan (v1) [final].png",
                "base64": STANDARD.encode(b"not really a png"),
            }),
        )
        .json();
    let markdown = str_of(&up["markdown"]);
    // Brackets in the alt text would end it early.
    assert!(
        markdown.starts_with("![my plan (v1) \\[final\\].png](/assets/"),
        "{markdown}"
    );
    let link = markdown.split("](").nth(1).unwrap().trim_end_matches(')');
    assert!(
        !link.contains([' ', '(', '[', ']']),
        "the link target is not encoded: {link}"
    );
}
