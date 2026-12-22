//! Markdown sections: the headings of a page, which one a reference names, and edits to one
//! section. A section runs from its heading to the next heading of the same or a higher level,
//! so it holds its subsections. Only ATX headings (`## Title`) count, and not inside code or HTML blocks.

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag};

/// One heading and the section under it. Offsets are byte positions in the content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub level: usize,
    pub title: String,
    /// Start of the heading line.
    pub start: usize,
    /// Start of the line after the heading line.
    pub body: usize,
    /// End of the section.
    pub end: usize,
    /// 1-based line of the heading.
    pub line: usize,
    /// Titles of the enclosing headings, then this one.
    pub chain: Vec<String>,
}

impl Heading {
    pub fn path(&self) -> String {
        self.chain.join(" > ")
    }
}

fn atx(line: &str) -> Option<(usize, String)> {
    let line = line.trim_end_matches(['\r', '\n']);
    let rest = line.trim_start_matches(' ');
    if line.len() - rest.len() > 3 {
        return None;
    }
    let level = rest.chars().take_while(|c| *c == '#').count();
    let after = &rest[level..];
    if !(1..=6).contains(&level) || !(after.is_empty() || after.starts_with([' ', '\t'])) {
        return None;
    }
    let title = after.trim();
    let closed = title.trim_end_matches('#');
    let title = if closed.is_empty() || closed.ends_with([' ', '\t']) {
        closed.trim()
    } else {
        title
    };
    Some((level, title.to_string()))
}

/// Byte ranges of the code blocks, fenced or indented, and of the HTML blocks. A Markdown
/// parser finds them, because a fence may sit in a list item or a quote and then ends where
/// that does. Comments are left out: one never closed would hide the rest of the page.
fn opaque_blocks(content: &str) -> Vec<Range<usize>> {
    Parser::new(content)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            let opaque = match event {
                Event::Start(Tag::CodeBlock(_)) => true,
                Event::Start(Tag::HtmlBlock) => {
                    !content[range.clone()].trim_start().starts_with("<!--")
                }
                _ => false,
            };
            opaque.then_some(range)
        })
        .collect()
}

pub fn headings(content: &str) -> Vec<Heading> {
    let mut found: Vec<Heading> = Vec::new();
    let opaque = opaque_blocks(content);
    let mut at = 0;
    for (index, line) in content.split_inclusive('\n').enumerate() {
        let start = at;
        at += line.len();
        if opaque.iter().any(|block| block.contains(&start)) {
            continue;
        }
        if let Some((level, title)) = atx(line) {
            found.push(Heading {
                level,
                title,
                start,
                body: at,
                end: content.len(),
                line: index + 1,
                chain: Vec::new(),
            });
        }
    }
    // Open sections, outermost first: a heading closes the ones of its level or deeper.
    let mut open_sections: Vec<usize> = Vec::new();
    for i in 0..found.len() {
        while let Some(&top) = open_sections.last()
            && found[top].level >= found[i].level
        {
            found[top].end = found[i].start;
            open_sections.pop();
        }
        let mut chain: Vec<String> = open_sections
            .iter()
            .map(|&j| found[j].title.clone())
            .collect();
        chain.push(found[i].title.clone());
        found[i].chain = chain;
        open_sections.push(i);
    }
    found
}

fn norm(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn listed(headings: &[Heading], which: impl Iterator<Item = usize>, max: usize) -> String {
    let mut lines: Vec<String> = which
        .map(|i| {
            format!(
                "#{} {} (line {})",
                i + 1,
                headings[i].path(),
                headings[i].line
            )
        })
        .collect();
    if lines.len() > max {
        let more = lines.len() - max;
        lines.truncate(max);
        lines.push(format!("… and {more} more"));
    }
    lines.join("\n")
}

/// The index of the heading a reference names: `#3` (the number in the outline), a heading's
/// text, or a path such as `Setup > Install` (the last headings of the chain; case and spacing
/// ignored). `Err` says why not, with the candidates.
pub fn find(headings: &[Heading], reference: &str) -> Result<usize, String> {
    let reference = reference.trim();
    if let Some(n) = reference
        .strip_prefix('#')
        .and_then(|d| d.parse::<usize>().ok())
    {
        return if (1..=headings.len()).contains(&n) {
            Ok(n - 1)
        } else {
            Err(format!(
                "there is no section #{n}; the page has {} headings",
                headings.len()
            ))
        };
    }
    // A model may copy the heading with its hashes.
    let wanted: Vec<String> = reference
        .trim_start_matches('#')
        .split('>')
        .map(norm)
        .collect();
    let matches: Vec<usize> = (0..headings.len())
        .filter(|i| {
            let chain = &headings[*i].chain;
            chain.len() >= wanted.len()
                && chain[chain.len() - wanted.len()..]
                    .iter()
                    .zip(&wanted)
                    .all(|(have, want)| norm(have) == *want)
        })
        .collect();
    match matches.as_slice() {
        [one] => Ok(*one),
        [] => Err(format!(
            "no heading \"{reference}\"; the page has:\n{}",
            if headings.is_empty() {
                "(no headings)".to_string()
            } else {
                listed(headings, 0..headings.len(), 15)
            }
        )),
        many => Err(format!(
            "\"{reference}\" matches {} sections; name one by a longer path or its #number:\n{}",
            many.len(),
            listed(headings, many.iter().copied(), 10)
        )),
    }
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

const MAX_OUTLINE_LINES: usize = 300;

/// One line per heading, indented by level: `#n Title (offset, length)`, in characters.
pub fn outline(content: &str, headings: &[Heading]) -> String {
    if headings.is_empty() {
        return "(no headings: read it in parts with offset and limit)".into();
    }
    let mut lines: Vec<String> = Vec::new();
    let (mut counted_to, mut counted) = (0, 0);
    for (i, h) in headings.iter().enumerate() {
        if i == MAX_OUTLINE_LINES {
            lines.push(format!("… {} more headings", headings.len() - i));
            break;
        }
        counted += chars(&content[counted_to..h.start]);
        counted_to = h.start;
        lines.push(format!(
            "{}#{} {} ({}, {})",
            "  ".repeat(h.level - 1),
            i + 1,
            h.title,
            counted,
            chars(&content[h.start..h.end])
        ));
    }
    lines.join("\n")
}

/// A part of a text, in characters.
pub struct Window<'a> {
    pub text: &'a str,
    pub from: usize,
    pub to: usize,
    pub total: usize,
}

/// `limit` characters from `offset`; `Err` when `offset` is past the end.
pub fn window(text: &str, offset: usize, limit: usize) -> Result<Window<'_>, String> {
    let total = chars(text);
    if offset > total || (offset == total && offset > 0) {
        return Err(format!(
            "offset {offset} is past the end ({total} characters)"
        ));
    }
    let mut at = text.char_indices().map(|(i, _)| i).chain([text.len()]);
    let start = at.nth(offset).unwrap_or(text.len());
    let end = at.nth(limit.saturating_sub(1)).unwrap_or(text.len());
    Ok(Window {
        text: &text[start..end],
        from: offset,
        to: (offset + limit).min(total),
        total,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    Replace,
    Append,
    Prepend,
}

/// `content` with the text of section `heading` replaced, or added at its end or start. The
/// heading line stays; the text sits between blank lines, in the page's own line endings.
pub fn edit(content: &str, heading: &Heading, how: Edit, text: &str) -> String {
    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut head = content[..heading.body].to_string();
    if !head.ends_with('\n') {
        head.push_str(eol);
    }
    let body = content[heading.body..heading.end].trim_matches(['\r', '\n']);
    let tail = &content[heading.end..];
    let new = text
        .replace("\r\n", "\n")
        .trim_matches('\n')
        .replace('\n', eol);
    let joined = |first: &str, second: &str| match (first.is_empty(), second.is_empty()) {
        (false, false) => format!("{first}{eol}{eol}{second}"),
        _ => format!("{first}{second}"),
    };
    let core = match how {
        Edit::Replace => new,
        Edit::Append => joined(body, &new),
        Edit::Prepend => joined(&new, body),
    };
    let mut out = head;
    if !core.is_empty() {
        out.push_str(&format!("{eol}{core}{eol}"));
    }
    if !tail.is_empty() {
        out.push_str(eol);
    }
    out.push_str(tail);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "intro\n\n# Guide\n\nhello\n\n## Setup\n\nsteps\n\n### Install\n\nrun it\n\n## Use\n\n```\n# not a heading\n```\n\n# Other ##\n\nend\n";

    #[test]
    fn finds_headings_and_ends_each_section_at_the_next_one_of_its_level_or_higher() {
        let h = headings(PAGE);
        let titles: Vec<_> = h.iter().map(|h| (h.level, h.title.as_str())).collect();
        assert_eq!(
            titles,
            [
                (1, "Guide"),
                (2, "Setup"),
                (3, "Install"),
                (2, "Use"),
                (1, "Other")
            ]
        );
        assert_eq!(h[1].path(), "Guide > Setup");
        assert_eq!(h[2].path(), "Guide > Setup > Install");
        assert!(PAGE[h[1].start..h[1].end].ends_with("run it\n\n"));
        assert!(PAGE[h[0].start..h[0].end].ends_with("```\n\n"));
        assert_eq!(h[4].end, PAGE.len());
        assert_eq!(h[0].line, 3);
    }

    #[test]
    fn ignores_hashes_in_code_and_lines_that_are_not_headings() {
        let h =
            headings("#nospace\n    # indented\n```md\n# a\n```\n~~~\n## b\n~~~\n####### 7\n#\n");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].title, "");
    }

    #[test]
    fn a_fence_opened_on_a_list_marker_line_hides_its_hashes_and_closes() {
        for (open, close) in [
            ("- ```sh", "  ```"),
            ("1. ```sh", "   ```"),
            ("* ~~~", "  ~~~"),
            ("- outer\n  - ```sh", "    ```"),
            ("- outer\n    - ```sh", "      ```"),
            ("10) ```", "    ```"),
        ] {
            // The code sits as deep as its closer, so it stays inside the list item.
            let indent = &close[..close.len() - close.trim_start().len()];
            let page = format!(
                "## Install\n\n{open}\n{indent}# not a heading\n{close}\n\n## Usage\n\nx\n"
            );
            for page in [page.clone(), page.replace('\n', "\r\n")] {
                let h = headings(&page);
                let titles: Vec<_> = h.iter().map(|h| h.title.as_str()).collect();
                assert_eq!(titles, ["Install", "Usage"], "{page:?}");
                assert!(edit(&page, &h[0], Edit::Replace, "new").contains("## Usage"));
            }
        }
    }

    #[test]
    fn an_unclosed_fence_in_a_list_item_ends_with_the_item() {
        for page in [
            "## Install\n\n- ```sh\n  make\n\n## Usage\n\nx\n",
            "## Install\n\n1. ~~~\n   make\nafter the list\n\n## Usage\n",
        ] {
            assert_eq!(headings(page).len(), 2, "{page:?}");
        }
    }

    #[test]
    fn hashes_in_an_html_block_are_not_headings() {
        // No blank line after the tag: Markdown shows all of it as HTML, the fence included.
        let page = "## Install\n\n<details>\n<summary>Linux</summary>\n```sh\n# as root\nmake\n```\n</details>\n\n## Usage\n\n<!-- ## Draft -->\n<!--\n## Later\n-->\n\n## End\n";
        let titles: Vec<_> = headings(page).into_iter().map(|h| h.title).collect();
        assert_eq!(titles, ["Install", "Usage", "Later", "End"]);
    }

    #[test]
    fn finds_by_text_path_number_and_refuses_the_ambiguous() {
        let page = "# A\n\n## Install\n\n# B\n\n## Install\n\n## Other\n";
        let h = headings(page);
        assert_eq!(find(&h, "other"), Ok(4));
        assert_eq!(find(&h, "  B > install "), Ok(3));
        assert_eq!(find(&h, "#2"), Ok(1));
        assert_eq!(find(&h, "## Other"), Ok(4));
        let both = find(&h, "Install").unwrap_err();
        assert!(both.contains("matches 2 sections"), "{both}");
        assert!(both.contains("#2 A > Install (line 3)"), "{both}");
        assert!(both.contains("#4 B > Install (line 7)"), "{both}");
        let none = find(&h, "Nope").unwrap_err();
        assert!(none.contains("#5 B > Other"), "{none}");
        assert!(find(&h, "#9").unwrap_err().contains("5 headings"));
    }

    #[test]
    fn outlines_in_characters() {
        let page = "é\n# Aé\n\nx\n\n## B\n\ny\n";
        let h = headings(page);
        assert_eq!(outline(page, &h), "#1 Aé (2, 17)\n  #2 B (11, 8)");
        assert!(outline("plain", &[]).contains("no headings"));
    }

    #[test]
    fn windows_cut_on_characters() {
        let w = window("aébcd", 1, 2).unwrap();
        assert_eq!((w.text, w.from, w.to, w.total), ("éb", 1, 3, 5));
        let w = window("abc", 0, 10).unwrap();
        assert_eq!((w.text, w.to), ("abc", 3));
        assert!(window("abc", 4, 1).is_err());
        assert!(window("abc", 3, 1).is_err());
        assert_eq!(window("", 0, 5).unwrap().text, "");
    }

    #[test]
    fn edits_one_section() {
        let page = "# A\n\none\n\n## B\n\ntwo\n\n# C\n\nthree\n";
        let h = headings(page);
        assert_eq!(
            edit(page, &h[1], Edit::Replace, "new\n"),
            "# A\n\none\n\n## B\n\nnew\n\n# C\n\nthree\n"
        );
        assert_eq!(
            edit(page, &h[0], Edit::Append, "more"),
            "# A\n\none\n\n## B\n\ntwo\n\nmore\n\n# C\n\nthree\n"
        );
        assert_eq!(
            edit(page, &h[2], Edit::Prepend, "zero"),
            "# A\n\none\n\n## B\n\ntwo\n\n# C\n\nzero\n\nthree\n"
        );
        assert_eq!(
            edit(page, &h[2], Edit::Append, "four"),
            "# A\n\none\n\n## B\n\ntwo\n\n# C\n\nthree\n\nfour\n"
        );
        assert_eq!(
            edit(page, &h[1], Edit::Replace, ""),
            "# A\n\none\n\n## B\n\n# C\n\nthree\n"
        );
    }

    #[test]
    fn edits_keep_windows_line_endings_and_a_heading_without_a_final_newline() {
        let page = "# A\r\n\r\none\r\n\r\n# B";
        let h = headings(page);
        assert_eq!(
            edit(page, &h[0], Edit::Append, "x\ny"),
            "# A\r\n\r\none\r\n\r\nx\r\ny\r\n\r\n# B"
        );
        assert_eq!(
            edit(page, &h[1], Edit::Replace, "z"),
            "# A\r\n\r\none\r\n\r\n# B\r\n\r\nz\r\n"
        );
    }
}
