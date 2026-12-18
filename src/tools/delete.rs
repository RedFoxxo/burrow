use serde_json::json;

use super::read::handler;
use super::{Tool, failed, params, stale, success, with_page};
use crate::format::find_node;
use crate::schema::{boolean, trimmed};
use crate::wiki::Page;

/// How many deleted descendants an answer lists.
const LISTED: usize = 50;

/// Paths of every page below `node`; past [`LISTED`] a last entry counts the rest.
fn descendant_paths(node: &Page) -> Vec<String> {
    fn walk(node: &Page, out: &mut Vec<String>) {
        for child in &node.children {
            out.push(child.path.clone());
            walk(child, out);
        }
    }
    let mut paths = Vec::new();
    walk(node, &mut paths);
    if paths.len() > LISTED {
        let more = paths.len() - LISTED;
        paths.truncate(LISTED);
        paths.push(format!("… and {more} more"));
    }
    paths
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "delete_page",
            description: "Delete a page; a page with children is refused unless recursive is true.",
            fields: vec![
                params::page(),
                params::version(),
                boolean("recursive")
                    .optional()
                    .describe("Also delete every page below it; only when the user asked for that"),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                stale(&p, &args.str("version"))?;
                let recursive = args.opt_bool("recursive") == Some(true);
                // The version covers this page only: name what goes with it, so the answer
                // tells the user what was deleted below it.
                let below = match ctx.wiki.tree_fresh().await {
                    Ok(tree) if recursive => find_node(&tree, &p.id)
                        .map(descendant_paths)
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                ctx.wiki
                    .remove(&p.id, &p.version, recursive)
                    .await
                    .map_err(failed(format!("Could not delete \"{}\"", p.path)))?;
                let mut out = json!({ "deleted": p.path, "id": p.id, "recursive": recursive });
                if !below.is_empty() {
                    out["alsoDeleted"] = json!(below);
                }
                success(out)
            }),
        },
        Tool {
            name: "delete_asset",
            description: "Delete a file attached to a page. Links to it in page content are not removed and will break; read_assets lists the files.",
            fields: vec![
                params::page(),
                trimmed("filename")
                    .nonempty()
                    .describe("File name, as read_assets lists it"),
            ],
            handler: handler!(|ctx, args| {
                let p = with_page(ctx, &args.str("page")).await?;
                let filename = args.str("filename");
                ctx.wiki
                    .delete_asset(&p.id, &filename)
                    .await
                    .map_err(failed(format!(
                        "Could not delete \"{filename}\" from \"{}\"",
                        p.path
                    )))?;
                success(json!({ "deleted": filename, "page": p.path }))
            }),
        },
    ]
}
