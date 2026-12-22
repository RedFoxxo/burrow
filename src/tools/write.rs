use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::general_purpose::GeneralPurpose;
use base64::engine::{DecodePaddingMode, GeneralPurposeConfig};
use std::sync::OnceLock;

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use regex::Regex;
use serde_json::{Map, Value, json};

use super::read::{DEFAULT_CONTENT_CHARS, handler};
use super::{
    Ctx, Tool, ToolResult, failed, failure, invalid, params, parent_id, stale, success, with_page,
};
use crate::format::changed_out;
use crate::schema::{Field, boolean, integer, names, one_of, record, text, texts, trimmed};
use crate::sections::{self, Edit};
use crate::wiki::{Page, PageUpdate};

/// LeafWiki's own rule (internal/core/tree/slug_service.go).
const SLUG: &str = "^[a-zA-Z0-9]+(-[a-zA-Z0-9]+)*$";
const FILE_NAME: &str = r"^[^/\\]+$";

fn slug() -> Field {
    trimmed("slug")
        .pattern(SLUG, "letters and digits, single dashes between them")
        .optional()
        .describe("URL segment; omit to derive it from the title")
}
fn tags() -> Field {
    names("tags")
        .describe("Full tag list, replaces the current one")
        .optional()
}
fn properties() -> Field {
    record("properties")
        .describe("Full property map, replaces the current one")
        .optional()
}

#[derive(Default)]
struct Changes {
    title: Option<String>,
    slug: Option<String>,
    content: Option<String>,
    tags: Option<Vec<String>>,
    properties: Option<Map<String, Value>>,
}

/// Saves `page` with the given changes, keeping everything else as it is.
async fn save(ctx: &Ctx, page: &Page, changes: Changes) -> crate::http::Res<Page> {
    let update = PageUpdate {
        version: page.version.clone(),
        title: changes.title.unwrap_or_else(|| page.title.clone()),
        slug: changes.slug.unwrap_or_else(|| page.slug.clone()),
        content: changes.content.or_else(|| page.content.clone()),
        tags: changes
            .tags
            .or_else(|| page.tags.clone())
            .unwrap_or_default(),
        properties: changes
            .properties
            .or_else(|| page.properties.clone())
            .unwrap_or_default(),
    };
    ctx.wiki.update(&page.id, update).await
}

/// How often a merge write reads the page and tries again after a concurrent edit.
const MERGE_ATTEMPTS: usize = 3;

/// Reads the page, builds the changes from what it holds now and saves them. A tool that takes no
/// version merges into whatever is current: when someone edits the page between the read and the
/// save (`page_version_conflict`), it reads again and merges again instead of failing.
async fn merge_save(
    ctx: &Ctx,
    reference: &str,
    merge: impl Fn(&Page) -> Result<Changes, ToolResult>,
    summary: impl Fn(&str) -> String,
) -> Result<Page, ToolResult> {
    let mut attempt = 1;
    loop {
        let page = with_page(ctx, reference).await?;
        let changes = merge(&page)?;
        match save(ctx, &page, changes).await {
            Ok(saved) => return Ok(saved),
            Err(e)
                if e.code.as_deref() == Some("page_version_conflict")
                    && attempt < MERGE_ATTEMPTS =>
            {
                attempt += 1;
            }
            Err(e) => return Err(failure(summary(&page.path), Some(&e))),
        }
    }
}

async fn suggest_slug(ctx: &Ctx, title: &str, parent: Option<&str>) -> Result<String, ToolResult> {
    let r = ctx
        .wiki
        .slug(title, parent, None)
        .await
        .map_err(failed(format!("Could not derive a slug from \"{title}\"")))?;
    Ok(r.get("slug")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string())
}

fn regex(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid regex"))
}

/// The id of the tree node a reference (id or path) names.
fn by_reference(node: &Page, reference: &str) -> Option<String> {
    let path = crate::wiki::normalize_path(reference);
    if node.id != "root" && (node.id == reference.trim() || (!path.is_empty() && node.path == path))
    {
        return Some(node.id.clone());
    }
    node.children
        .iter()
        .find_map(|c| by_reference(c, reference))
}

/// Files above this size are checked against the wiki's upload limit before they are sent.
const LIMIT_CHECK_FROM_BYTES: usize = 1 << 20;

/// What a link target must not contain raw: spaces and the characters that end or open it.
const LINK_TARGET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'(')
    .add(b')')
    .add(b'[')
    .add(b']')
    .add(b'<')
    .add(b'>')
    .add(b'"')
    .add(b'\\');

/// `[name](file)` or `![name](file)`, with the name's brackets escaped and the path encoded.
fn markdown_link(name: &str, file: &str, image: bool) -> String {
    let mut label = String::new();
    for c in name.chars() {
        if matches!(c, '[' | ']' | '\\') {
            label.push('\\');
        }
        label.push(c);
    }
    let target = utf8_percent_encode(file, LINK_TARGET);
    format!("{}[{label}]({target})", if image { "!" } else { "" })
}

/// Node's base64 decoder: both alphabets, padding optional, a dangling last character ignored.
fn decode_base64(data: &str) -> Option<Vec<u8>> {
    let mut standard: String = data
        .trim_end_matches('=')
        .chars()
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    if standard.len() % 4 == 1 {
        standard.pop();
    }
    let lenient = GeneralPurpose::new(
        &STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_padding_mode(DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );
    lenient.decode(standard).ok()
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "write_create_page",
            description: "Create a page, or a section (a folder-like page for children), under a parent, optionally with content, tags and properties; answers with its id, path and version. To create a whole missing path at once, use write_ensure_path.",
            fields: vec![
                params::parent(),
                trimmed("title").nonempty().describe("Page title"),
                slug(),
                params::kind().optional(),
                text("content")
                    .optional()
                    .describe("Markdown; default \"# Title\""),
                tags(),
                properties(),
            ],
            handler: handler!(|ctx, args| {
                let parent = parent_id(ctx, args.opt_str("parent").as_deref()).await?;
                let title = args.str("title");
                let page_slug = match args.opt_str("slug").filter(|s| !s.is_empty()) {
                    Some(s) => s,
                    None => suggest_slug(ctx, &title, parent.as_deref()).await?,
                };
                let kind = args.opt_str("kind").unwrap_or_else(|| "page".into());
                let created = ctx
                    .wiki
                    .create(parent.as_deref(), &title, &page_slug, &kind)
                    .await
                    .map_err(failed(format!("Could not create \"{title}\"")))?;
                let (content, tags, properties) = (
                    args.opt_str("content"),
                    args.opt_strs("tags"),
                    args.opt_map("properties"),
                );
                if content.is_none() && tags.is_none() && properties.is_none() {
                    return success(changed_out(&created));
                }
                // LeafWiki creates empty pages; content, tags and properties are a second, versioned save.
                let saved = save(ctx, &created, Changes { content, tags, properties, ..Changes::default() }).await.map_err(failed(format!(
                    "Created \"{}\" (id {}), but saving its content, tags or properties failed: retry with write_update_page",
                    created.path, created.id
                )))?;
                success(changed_out(&saved))
            }),
        },
        Tool {
            name: "write_ensure_path",
            description: "Make sure a path exists, creating every missing segment; the last one gets the title.",
            fields: vec![
                trimmed("path")
                    .nonempty()
                    .describe("Wiki path like docs/team/onboarding"),
                trimmed("title")
                    .nonempty()
                    .describe("Title of the last segment"),
                params::kind()
                    .optional()
                    .describe("Of the last segment; section: a folder-like page for children"),
            ],
            handler: handler!(|ctx, args| {
                let path = args.str("path");
                let kind = args.opt_str("kind").unwrap_or_else(|| "page".into());
                let page = ctx
                    .wiki
                    .ensure(&path, &args.str("title"), &kind)
                    .await
                    .map_err(failed(format!("Could not create the path \"{path}\"")))?;
                success(changed_out(&page))
            }),
        },
        Tool {
            name: "write_update_page",
            description: "Change a page's title, slug, content, tags or properties; fields you leave out stay as they are.",
            fields: vec![
                params::page(),
                params::version(),
                trimmed("title").nonempty().optional().describe("New title"),
                slug().describe("New URL segment; changes the path, which can break links"),
                text("content")
                    .optional()
                    .describe("Full new Markdown content"),
                boolean("whole").optional().describe(
                    "Needed to replace content of over 30000 characters: confirms you have read the whole page",
                ),
                tags(),
                properties(),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                stale(&p, &args.str("version"))?;
                let changes = Changes {
                    title: args.opt_str("title"),
                    slug: args.opt_str("slug"),
                    content: args.opt_str("content"),
                    tags: args.opt_strs("tags"),
                    properties: args.opt_map("properties"),
                };
                if changes.title.is_none()
                    && changes.slug.is_none()
                    && changes.content.is_none()
                    && changes.tags.is_none()
                    && changes.properties.is_none()
                {
                    return Err(invalid("nothing to change"));
                }
                // read_page cuts long pages; sending back what was seen would delete the rest.
                if changes.content.is_some()
                    && args.opt_bool("whole") != Some(true)
                    && p.text().chars().count() > DEFAULT_CONTENT_CHARS
                {
                    return Err(invalid(format!(
                        "\"{}\" is longer than read_page shows at once, so replacing its content could delete what you did not read; change a part with write_edit_section or write_edit_text, or read the rest with offset and pass whole: true",
                        p.path
                    )));
                }
                let saved = save(ctx, &p, changes)
                    .await
                    .map_err(failed(format!("Could not update \"{}\"", p.path)))?;
                success(changed_out(&saved))
            }),
        },
        Tool {
            name: "write_edit_text",
            description: "Replace one exact passage of a page's content, without sending the whole page.",
            fields: vec![
                params::page(),
                params::version(),
                text("find")
                    .nonempty()
                    .describe("Exact text, occurring once in the page"),
                text("replace").describe("New text; empty removes the passage"),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                stale(&p, &args.str("version"))?;
                let (mut find, mut replace) = (args.str("find"), args.str("replace"));
                let content = p.text();
                // The model sends \n; a page saved with Windows line endings holds \r\n.
                if !content.contains(&find) && content.contains("\r\n") {
                    let windows = |t: &str| t.replace("\r\n", "\n").replace('\n', "\r\n");
                    (find, replace) = (windows(&find), windows(&replace));
                }
                let Some(at) = content.find(&find) else {
                    return Err(invalid(format!(
                        "the text to replace is not in \"{}\"; read the page again and copy it exactly",
                        p.path
                    )));
                };
                // Overlapping matches count too, as with indexOf(find, at + 1).
                let next = at + content[at..].chars().next().map_or(1, char::len_utf8);
                if content[next..].contains(&find) {
                    return Err(invalid(format!(
                        "the text to replace occurs more than once in \"{}\"; include more of the surrounding text",
                        p.path
                    )));
                }
                let edited = format!("{}{replace}{}", &content[..at], &content[at + find.len()..]);
                let saved = save(
                    ctx,
                    &p,
                    Changes {
                        content: Some(edited),
                        ..Changes::default()
                    },
                )
                .await
                .map_err(failed(format!("Could not edit \"{}\"", p.path)))?;
                success(changed_out(&saved))
            }),
        },
        Tool {
            name: "write_edit_section",
            description: "Replace, append to or prepend to one section of a page (a heading and everything under it, subsections included) without sending the rest. Replace keeps the heading line; append goes after the subsections. Headings: read_page with outline.",
            fields: vec![
                params::page(),
                params::version(),
                trimmed("section").nonempty().describe(
                    "Heading text, a path like \"Setup > Install\", or #n from the outline; ambiguous ones are refused",
                ),
                one_of("mode", &["replace", "append", "prepend"]),
                text("text").describe("Markdown to put in; the heading line is not part of it"),
                boolean("whole").optional().describe(
                    "Needed to replace a section of over 30000 characters: confirms you have read the whole section",
                ),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                stale(&p, &args.str("version"))?;
                let how = match args.str("mode").as_str() {
                    "append" => Edit::Append,
                    "prepend" => Edit::Prepend,
                    _ => Edit::Replace,
                };
                let text = args.str("text");
                if how != Edit::Replace && text.trim().is_empty() {
                    return Err(invalid("there is no text to add"));
                }
                let content = p.text();
                let headings = sections::headings(content);
                let at = sections::find(&headings, &args.str("section")).map_err(|why| {
                    invalid(format!("in \"{}\": {why}", p.path))
                })?;
                let section = &headings[at];
                // As in write_update_page: read_page cuts a long section too.
                if how == Edit::Replace
                    && args.opt_bool("whole") != Some(true)
                    && content[section.start..section.end].chars().count() > DEFAULT_CONTENT_CHARS
                {
                    return Err(invalid(format!(
                        "section \"{}\" of \"{}\" is longer than read_page shows at once, so replacing it could delete what you did not read; change a part with write_edit_text or a subsection, or read the rest with offset and pass whole: true",
                        section.path(),
                        p.path
                    )));
                }
                let edited = sections::edit(content, section, how, &text);
                let saved = save(
                    ctx,
                    &p,
                    Changes {
                        content: Some(edited),
                        ..Changes::default()
                    },
                )
                .await
                .map_err(failed(format!("Could not edit \"{}\"", p.path)))?;
                success(changed_out(&saved))
            }),
        },
        Tool {
            name: "write_append",
            description: "Add Markdown at the end of a page, after a blank line; the rest stays as it is. Needs no version: it appends to the latest one. To change existing text, use write_edit_text.",
            fields: vec![
                params::page(),
                text("text").nonempty().describe("Markdown to add"),
            ],
            handler: handler!(|ctx, args| {
                let added = args.str("text");
                let saved = merge_save(
                    ctx,
                    &args.str("page"),
                    |p| {
                        let content = p.text();
                        let sep = if content.is_empty() || content.ends_with("\n\n") {
                            ""
                        } else if content.ends_with('\n') {
                            "\n"
                        } else {
                            "\n\n"
                        };
                        Ok(Changes {
                            content: Some(format!("{content}{sep}{added}")),
                            ..Changes::default()
                        })
                    },
                    |path| format!("Could not append to \"{path}\""),
                )
                .await?;
                success(changed_out(&saved))
            }),
        },
        Tool {
            name: "write_tags",
            description: "Add or remove tags on a page, keeping its other tags; answers with the new tag list. To replace the whole list, use write_update_page.",
            fields: vec![
                params::page(),
                names("add").optional().describe("Tags to add"),
                names("remove").optional().describe("Tags to remove"),
            ],
            handler: handler!(|ctx, args| {
                let (add, remove) = (
                    args.opt_strs("add").unwrap_or_default(),
                    args.opt_strs("remove").unwrap_or_default(),
                );
                if add.is_empty() && remove.is_empty() {
                    return Err(invalid("give tags to add or remove"));
                }
                let saved = merge_save(
                    ctx,
                    &args.str("page"),
                    |p| {
                        let mut next: Vec<String> = Vec::new();
                        for tag in p.tags.iter().flatten().chain(&add) {
                            if !next.contains(tag) && !remove.contains(tag) {
                                next.push(tag.clone());
                            }
                        }
                        Ok(Changes {
                            tags: Some(next),
                            ..Changes::default()
                        })
                    },
                    |path| format!("Could not change the tags of \"{path}\""),
                )
                .await?;
                let mut out = changed_out(&saved);
                out["tags"] = json!(saved.tags);
                success(out)
            }),
        },
        Tool {
            name: "write_properties",
            description: "Set or remove properties (key-value page metadata) on a page, keeping the others; answers with the new properties. To replace them all, use write_update_page.",
            fields: vec![
                params::page(),
                record("set").optional().describe("Keys and values to set"),
                texts("remove").optional().describe("Keys to remove"),
            ],
            handler: handler!(|ctx, args| {
                let (set, remove) = (
                    args.opt_map("set").unwrap_or_default(),
                    args.opt_strs("remove").unwrap_or_default(),
                );
                if set.is_empty() && remove.is_empty() {
                    return Err(invalid("give properties to set or remove"));
                }
                let saved = merge_save(
                    ctx,
                    &args.str("page"),
                    |p| {
                        let mut next = p.properties.clone().unwrap_or_default();
                        next.extend(set.clone());
                        next.retain(|k, _| !remove.contains(k));
                        Ok(Changes {
                            properties: Some(next),
                            ..Changes::default()
                        })
                    },
                    |path| format!("Could not change the properties of \"{path}\""),
                )
                .await?;
                let mut out = changed_out(&saved);
                out["properties"] = json!(saved.properties);
                success(out)
            }),
        },
        Tool {
            name: "write_move",
            description: "Move a page (with its children) under another parent; links to it are not rewritten (see write_refactor).",
            fields: vec![
                params::page(),
                trimmed("parent")
                    .nonempty()
                    .describe("New parent id or path; \"/\" for the top level"),
                integer("position", Some(0), None)
                    .optional()
                    .describe("Index among the new siblings; default last"),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                let target = parent_id(ctx, Some(&args.str("parent"))).await?;
                ctx.wiki
                    .move_page(
                        &p.id,
                        &p.version,
                        target.as_deref().unwrap_or("root"),
                        args.opt_int("position"),
                    )
                    .await
                    .map_err(failed(format!("Could not move \"{}\"", p.path)))?;
                match ctx.wiki.page(&p.id).await {
                    Ok(moved) => success(changed_out(&moved)),
                    Err(_) => success(json!({ "id": p.id, "moved": true })),
                }
            }),
        },
        Tool {
            name: "write_sort",
            description: "Reorder the children of a page, or the top level; answers with the ids in their new order. Pages keep their parent: to move one elsewhere, use write_move.",
            fields: vec![
                trimmed("parent")
                    .nonempty()
                    .describe("Parent id or path; \"/\" for the top level"),
                names("order")
                    .nonempty()
                    .describe("Every child id or path, in the new order"),
            ],
            handler: handler!(|ctx, args| {
                let parent = args.str("parent");
                let target = parent_id(ctx, Some(&parent)).await?;
                // One tree read names most children; only the ones it lacks are looked up.
                let tree = ctx.wiki.tree_fresh().await.ok();
                let mut ids = Vec::new();
                for reference in args.opt_strs("order").unwrap_or_default() {
                    let known = tree.as_ref().and_then(|t| by_reference(t, &reference));
                    if let Some(id) = known {
                        ids.push(id);
                        continue;
                    }
                    let child = ctx
                        .wiki
                        .resolve(&reference)
                        .await
                        .map_err(failed(format!("Child \"{reference}\" not found")))?;
                    ids.push(child.id);
                }
                ctx.wiki
                    .sort(target.as_deref().unwrap_or("root"), &ids)
                    .await
                    .map_err(failed(format!(
                        "Could not sort the children of \"{parent}\""
                    )))?;
                success(json!({ "sorted": ids }))
            }),
        },
        Tool {
            name: "write_pin",
            description: "Pin a page so it stays above its unpinned siblings in the tree, or unpin it; answers with the page.",
            fields: vec![
                params::page(),
                boolean("pinned").describe("true pins, false unpins"),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                let pinned = args.opt_bool("pinned").unwrap_or(false);
                let verb = if pinned { "pin" } else { "unpin" };
                let r = ctx
                    .wiki
                    .pin(&p.id, &p.version, pinned)
                    .await
                    .map_err(failed(format!("Could not {verb} \"{}\"", p.path)))?;
                success(changed_out(&r))
            }),
        },
        Tool {
            name: "write_favorite",
            description: "Add a page to the signed-in user's favorites, or remove it; only that user sees them. List them with read_favorites.",
            fields: vec![
                params::page(),
                boolean("favorite").describe("true adds, false removes"),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                let favorite = args.opt_bool("favorite").unwrap_or(false);
                ctx.wiki
                    .favorite(&p.id, favorite)
                    .await
                    .map_err(failed(format!(
                        "Could not change the favorite \"{}\"",
                        p.path
                    )))?;
                success(json!({ "id": p.id, "path": p.path, "favorite": favorite }))
            }),
        },
        Tool {
            name: "write_convert",
            description: "Turn an existing page into a section (a folder-like page that holds children) or a section into a page; answers with the page. Use it when a page should get children; to create a new section, use write_create_page with kind section. A section that still has children stays one: move them out first with write_move.",
            fields: vec![params::page(), params::kind()],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                let kind = args.str("kind");
                if p.kind == kind {
                    return Err(invalid(format!("\"{}\" is already a {kind}", p.path)));
                }
                ctx.wiki
                    .convert(&p.id, &p.version, &kind)
                    .await
                    .map_err(failed(format!(
                        "Could not convert \"{}\" to a {kind}",
                        p.path
                    )))?;
                match ctx.wiki.page(&p.id).await {
                    Ok(after) => success(changed_out(&after)),
                    Err(_) => success(json!({ "id": p.id, "kind": kind })),
                }
            }),
        },
        Tool {
            name: "write_copy",
            description: "Copy a page's content, tags, properties and files to a new page with a new title under a parent; the original stays. Answers with the copy's id and path.",
            fields: vec![
                params::page(),
                params::parent(),
                trimmed("title").nonempty().describe("Title of the copy"),
                slug(),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                let target = parent_id(ctx, args.opt_str("parent").as_deref()).await?;
                let title = args.str("title");
                let copy_slug = match args.opt_str("slug").filter(|s| !s.is_empty()) {
                    Some(s) => s,
                    None => suggest_slug(ctx, &title, target.as_deref()).await?,
                };
                let r = ctx
                    .wiki
                    .copy(&p.id, target.as_deref(), &title, &copy_slug)
                    .await
                    .map_err(failed(format!("Could not copy \"{}\"", p.path)))?;
                success(changed_out(&r))
            }),
        },
        Tool {
            name: "write_refactor",
            description: "Rename or move a page and rewrite the links that point to it (needs link refactoring on; preview with read_refactor_preview).",
            fields: vec![
                params::page(),
                params::version(),
                trimmed("title")
                    .nonempty()
                    .optional()
                    .describe("New title (rename)"),
                slug().describe("New slug (rename)"),
                params::parent().describe("New parent id or path (move); \"/\" for the top level"),
                integer("position", Some(0), None)
                    .optional()
                    .describe("Index among the new siblings; default last"),
                boolean("rewriteLinks").optional().describe("Default true"),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                stale(&p, &args.str("version"))?;
                // An empty parent is one left out; "/" is the top level.
                let parent = args.opt_str("parent").filter(|p| !p.is_empty());
                let target = parent_id(ctx, parent.as_deref()).await?;
                let moving = parent.is_some();
                let (title, new_slug) = (args.opt_str("title"), args.opt_str("slug"));
                if !moving && title.is_none() && new_slug.is_none() {
                    return Err(invalid("give a new title, slug or parent"));
                }
                let mut input = json!({
                    "version": p.version,
                    "kind": if moving { "move" } else { "rename" },
                    "title": title.unwrap_or_else(|| p.title.clone()),
                    "slug": new_slug.unwrap_or_else(|| p.slug.clone()),
                });
                if moving {
                    input["parentId"] = json!(target.as_deref().unwrap_or("root"));
                }
                input["rewriteLinks"] = json!(args.opt_bool("rewriteLinks") != Some(false));
                if let Some(position) = args.opt_int("position") {
                    input["position"] = json!(position);
                }
                let verb = if moving { "move" } else { "rename" };
                let r = ctx
                    .wiki
                    .refactor_apply(&p.id, input)
                    .await
                    .map_err(failed(format!(
                        "Could not {verb} \"{}\" (is link refactoring on? see read_wiki)",
                        p.path
                    )))?;
                success(changed_out(&r))
            }),
        },
        Tool {
            name: "write_restore_revision",
            description: "Bring a page back to a past revision (the current state stays in the history; the answer names its version as previousVersion).",
            fields: vec![
                params::page(),
                params::version().optional(),
                trimmed("revision")
                    .nonempty()
                    .describe("Revision id from read_revisions"),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                if let Some(version) = args.opt_str("version") {
                    stale(&p, &version)?;
                }
                let revision = args.str("revision");
                let r = ctx
                    .wiki
                    .restore(&p.id, &revision)
                    .await
                    .map_err(failed(format!(
                        "Could not restore revision {revision} of \"{}\"",
                        p.path
                    )))?;
                let mut out = changed_out(&r);
                out["previousVersion"] = json!(p.version);
                success(out)
            }),
        },
        Tool {
            name: "write_upload_asset",
            description: "Attach a file to a page from base64 data; answers with the Markdown link to embed it.",
            fields: vec![
                params::page(),
                trimmed("filename")
                    .nonempty()
                    .pattern(FILE_NAME, "a file name, not a path")
                    .describe("Name to store it under, e.g. diagram.png"),
                text("base64")
                    .nonempty()
                    .describe("File content as base64; local paths are not read"),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                let filename = args.str("filename");
                // Check first so a wrong file is never stored.
                static DATA_URL: OnceLock<Regex> = OnceLock::new();
                static SHAPE: OnceLock<Regex> = OnceLock::new();
                let raw = args.str("base64");
                let encoded = match regex(&DATA_URL, r"^data:[^,]*;base64,").find(&raw) {
                    Some(prefix) => &raw[prefix.end()..],
                    None => &raw,
                };
                let data: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
                drop(raw);
                if !regex(&SHAPE, r"^[A-Za-z0-9+/_-]+={0,2}$").is_match(&data) {
                    return Err(invalid(
                        "base64 is not base64 data: send only the encoded bytes",
                    ));
                }
                // Reading the wiki's limit costs a request: only for files that could exceed it.
                let size = data.len() / 4 * 3;
                if size > LIMIT_CHECK_FROM_BYTES
                    && let Ok(config) = ctx.wiki.config().await
                    && let Some(max) = config
                        .get("maxAssetUploadSizeBytes")
                        .and_then(Value::as_f64)
                        .filter(|max| *max > 0.0)
                    && size as f64 > max
                {
                    return Err(invalid(format!(
                        "the file is about {} MB; this wiki accepts at most {} MB per file",
                        size / 1_048_576,
                        (max / 1_048_576.0).floor()
                    )));
                }
                let Some(bytes) = decode_base64(&data) else {
                    return Err(invalid(
                        "base64 is not base64 data: send only the encoded bytes",
                    ));
                };
                drop(data);
                let r = ctx
                    .wiki
                    .upload(&p.id, &filename, bytes)
                    .await
                    .map_err(failed(format!(
                        "Could not attach \"{filename}\" to \"{}\"",
                        p.path
                    )))?;
                let file = r
                    .get("file")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                static IMAGE: OnceLock<Regex> = OnceLock::new();
                let embed = markdown_link(
                    &filename,
                    &file,
                    regex(&IMAGE, r"(?i)\.(png|jpe?g|gif|webp|svg)$").is_match(&filename),
                );
                success(
                    json!({ "file": file, "url": ctx.wiki.session.absolute(&file), "markdown": embed }),
                )
            }),
        },
        Tool {
            name: "write_rename_asset",
            description: "Rename a file attached to a page; answers with its new path and URL. Links to the old name in page content are not updated: fix them with write_edit_text.",
            fields: vec![
                params::page(),
                trimmed("from")
                    .nonempty()
                    .describe("Current file name, as read_assets lists it"),
                trimmed("to")
                    .nonempty()
                    .pattern(FILE_NAME, "a file name, not a path")
                    .describe("New file name"),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                let from = args.str("from");
                let r = ctx
                    .wiki
                    .rename_asset(&p.id, &from, &args.str("to"))
                    .await
                    .map_err(failed(format!(
                        "Could not rename \"{from}\" on \"{}\"",
                        p.path
                    )))?;
                let url = r
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                success(
                    json!({ "file": url, "url": ctx.wiki.session.absolute(&url), "note": "Links to the old name are not updated." }),
                )
            }),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::decode_base64;

    #[test]
    fn decodes_base64_the_way_node_does() {
        assert_eq!(decode_base64("aGk=").unwrap(), b"hi");
        assert_eq!(decode_base64("aGk").unwrap(), b"hi");
        assert_eq!(decode_base64("-_8").unwrap(), [0xfb, 0xff]);
        assert_eq!(decode_base64("aGkx_").unwrap(), b"hi1");
    }
}
