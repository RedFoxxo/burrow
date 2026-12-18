//! Long pages against a real LeafWiki: outline, sections, ranges, section edits, and a page tree
//! that is never shown stale after a change.

use serde_json::{Value, json};

use crate::client::Burrow;
use crate::leafwiki::{EDITOR, Wiki};
use crate::str_of;

/// Twelve chapters of about 10,000 characters each, with two subsections apiece and a heading-like
/// line inside a code fence that must not count.
fn handbook() -> String {
    let mut text = String::from("Preface before any heading.\n\n");
    for chapter in 1..=12 {
        text.push_str(&format!("# Chapter {chapter}\n\n"));
        text.push_str(&format!("Intro of chapter {chapter}. é\n\n"));
        for part in ["Setup", "Usage"] {
            text.push_str(&format!("## {part}\n\n"));
            text.push_str(&format!(
                "{} text of chapter {chapter}.\n",
                part.to_lowercase()
            ));
            text.push_str(&"filler words to make this long. ".repeat(150));
            text.push_str("\n\n");
        }
        text.push_str("```\n# not a heading\n```\n\n");
    }
    text
}

fn json_of(ed: &mut Burrow, args: Value) -> Value {
    ed.must("read_page", args).json()
}

#[test]
#[ignore = "starts a real LeafWiki, downloaded on the first run: cargo test -- --include-ignored"]
fn a_large_page_is_read_in_parts_by_outline_section_and_range() {
    let wiki = Wiki::start(&[]);
    let mut ed = Burrow::connect(&wiki.url, Some(&EDITOR), &[]);
    let content = handbook();
    let total = content.chars().count();
    assert!(total > 100_000, "the fixture is meant to be large: {total}");
    ed.must(
        "write_create_page",
        json!({ "title": "Handbook", "content": content }),
    );

    // The default answer is cut off, says so, and the parts add up to the page.
    let first = json_of(&mut ed, json!({ "page": "handbook" }));
    assert_eq!(first["chars"], format!("0-30000 of {total}"));
    assert!(str_of(&first["more"]).contains("offset 30000"));
    let mut joined = String::new();
    let mut offset = 0;
    loop {
        let part = json_of(
            &mut ed,
            json!({ "page": "handbook", "offset": offset, "limit": 40_000 }),
        );
        joined.push_str(str_of(&part["content"]));
        if part.get("more").is_none() {
            break;
        }
        offset += 40_000;
    }
    assert_eq!(joined, content);

    // The outline has the headings with their offsets, not the ones in code.
    let outline = json_of(&mut ed, json!({ "page": "handbook", "outline": true }));
    assert_eq!(outline["length"], total);
    let lines: Vec<&str> = str_of(&outline["outline"]).lines().collect();
    assert_eq!(lines.len(), 36, "{}", outline["outline"]);
    assert!(lines[0].starts_with("#1 Chapter 1 (29, "), "{}", lines[0]);
    assert!(lines[1].starts_with("  #2 Setup ("), "{}", lines[1]);

    // A section by number, by path and by text; ambiguity is refused with candidates.
    let chapter = json_of(&mut ed, json!({ "page": "handbook", "section": "#4" }));
    assert!(str_of(&chapter["content"]).starts_with("# Chapter 2\n"));
    assert!(str_of(&chapter["content"]).contains("usage text of chapter 2."));
    assert!(!str_of(&chapter["content"]).contains("chapter 3"));
    let usage = json_of(
        &mut ed,
        json!({ "page": "handbook", "section": "chapter 7 > usage" }),
    );
    assert!(str_of(&usage["content"]).starts_with("## Usage\n"));
    assert!(str_of(&usage["content"]).contains("chapter 7."));
    assert_eq!(usage["section"], "#21 Chapter 7 > Usage");
    let ambiguous = ed.call(
        "read_page",
        json!({ "page": "handbook", "section": "Setup" }),
    );
    assert!(ambiguous.is_error);
    assert!(
        ambiguous.text.contains("matches 12 sections")
            && ambiguous.text.contains("#2 Chapter 1 > Setup"),
        "{}",
        ambiguous.text
    );

    // Edit one section by the outline's number; everything else stays byte for byte.
    let page = json_of(&mut ed, json!({ "page": "handbook", "content": false }));
    let edited = ed
        .must(
            "write_edit_section",
            json!({ "page": "handbook", "version": page["version"], "section": "Chapter 5 > Setup", "mode": "replace", "text": "Rewritten.\n\n- one\n- two" }),
        )
        .json();
    assert_ne!(edited["version"], page["version"]);
    let after = ed
        .must(
            "read_page",
            json!({ "page": "handbook", "offset": 0, "limit": 500_000 }),
        )
        .json();
    let (start, end) = {
        let setup = "## Setup\n\nsetup text of chapter 5.";
        let start = content.find(setup).unwrap();
        (start, content[start..].find("```").unwrap() + start)
    };
    let usage_start = content[start..end].find("## Usage").unwrap() + start;
    let expected = format!(
        "{}## Setup\n\nRewritten.\n\n- one\n- two\n\n{}",
        &content[..start],
        &content[usage_start..]
    );
    assert_eq!(str_of(&after["content"]), expected);

    // The same version cannot edit twice.
    let stale = ed.call(
        "write_edit_section",
        json!({ "page": "handbook", "version": page["version"], "section": "Chapter 5 > Setup", "mode": "append", "text": "x" }),
    );
    assert!(
        stale.is_error && stale.text.contains("changed since your read"),
        "{}",
        stale.text
    );

    // A revision is read the same way.
    let revisions = ed
        .must("read_revisions", json!({ "page": "handbook" }))
        .json();
    let id = str_of(&revisions["revisions"][0]["id"]).to_string();
    let old = ed
        .must("read_revision", json!({ "page": "handbook", "revision": id, "section": "Chapter 1 > Usage", "limit": 40 }))
        .json();
    assert_eq!(old["content"].as_str().unwrap().chars().count(), 40);
    assert!(old["chars"].as_str().unwrap().starts_with("0-40 of "));
    assert!(old["more"].as_str().unwrap().contains("offset 40"));
}

#[test]
#[ignore = "starts a real LeafWiki, downloaded on the first run: cargo test -- --include-ignored"]
fn a_page_without_headings_is_read_by_range_and_the_tree_is_never_stale() {
    let wiki = Wiki::start(&[]);
    let mut ed = Burrow::connect(&wiki.url, Some(&EDITOR), &[]);
    ed.must(
        "write_create_page",
        json!({ "title": "Plain", "content": "no headings here, just words" }),
    );
    let outline = json_of(&mut ed, json!({ "page": "plain", "outline": true }));
    assert!(str_of(&outline["outline"]).contains("no headings"));
    let part = json_of(&mut ed, json!({ "page": "plain", "offset": 3, "limit": 8 }));
    assert_eq!(part["content"], "headings");
    let none = ed.call("write_edit_section", json!({ "page": "plain", "version": outline["version"], "section": "Intro", "mode": "append", "text": "x" }));
    assert!(
        none.is_error && none.text.contains("(no headings)"),
        "{}",
        none.text
    );

    // read_tree is cached for a few seconds; a change of ours must show at once.
    assert!(!ed.must("read_tree", json!({})).text.contains("Fresh"));
    ed.must("write_create_page", json!({ "title": "Fresh" }));
    assert!(ed.must("read_tree", json!({})).text.contains("Fresh"));
}

#[test]
#[ignore = "starts a real LeafWiki, downloaded on the first run: cargo test -- --include-ignored"]
fn a_long_page_is_not_replaced_by_content_read_in_part_unless_confirmed() {
    let wiki = Wiki::start(&[]);
    let mut ed = Burrow::connect(&wiki.url, Some(&EDITOR), &[]);
    let long = format!("# Long\n\n{}\nTAIL-MARK\n", "word ".repeat(7_000));
    let page = ed
        .must(
            "write_create_page",
            json!({ "title": "Long", "content": long }),
        )
        .json();
    let read = json_of(&mut ed, json!({ "page": "long" }));
    assert!(read.get("more").is_some());
    let cut = str_of(&read["content"]).to_string();

    let refused = ed.call(
        "write_update_page",
        json!({ "page": "long", "version": read["version"], "content": cut }),
    );
    assert!(
        refused.is_error && refused.text.contains("write_edit_section"),
        "{}",
        refused.text
    );
    assert!(
        str_of(&json_of(&mut ed, json!({ "page": "long", "offset": 30_000 }))["content"])
            .contains("TAIL-MARK")
    );

    let sent = ed.must(
        "write_update_page",
        json!({ "page": "long", "version": page["version"], "content": cut, "whole": true }),
    );
    assert!(!sent.is_error);
    let after = json_of(&mut ed, json!({ "page": "long" }));
    assert!(
        after.get("more").is_none(),
        "the kept part is all that is left"
    );

    // Section edits and tag changes keep working on a long page.
    let again = ed
        .must(
            "write_update_page",
            json!({ "page": "long", "version": after["version"], "content": long, "whole": true }),
        )
        .json();
    ed.must(
        "write_edit_section",
        json!({ "page": "long", "version": again["version"], "section": "Long", "mode": "append", "text": "end" }),
    );
    let current = json_of(&mut ed, json!({ "page": "long", "content": false }));
    ed.must(
        "write_edit_text",
        json!({ "page": "long", "version": current["version"], "find": "TAIL-MARK", "replace": "TAIL" }),
    );
}
