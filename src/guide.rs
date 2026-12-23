//! `guide`: print the pages that teach an agent this tool and Blood.

use anyhow::Result;

use crate::cli::{Global, GuideArgs, EXIT_PASS, EXIT_USAGE};

/// The pages, by name.
const PAGES: &[(&str, &str)] = &[
    ("loop", include_str!("../docs/guide/loop.md")),
    ("blood", include_str!("../docs/guide/blood.md")),
    ("errors", include_str!("../docs/guide/errors.md")),
    ("porting", include_str!("../docs/guide/porting.md")),
];

/// Implements `guide`.
pub fn run(global: &Global, args: &GuideArgs) -> Result<i32> {
    if args.list || args.page.is_none() {
        if let Some(page) = &args.page {
            let Some((_, text)) = PAGES.iter().find(|(name, _)| name == page) else {
                eprintln!("error: no page {page:?}; pages: loop, blood, errors, porting");
                return Ok(EXIT_USAGE);
            };
            if global.json {
                println!("{}", serde_json::json!({"ok": true, "page": page, "text": text}));
            } else {
                print!("{text}");
            }
            return Ok(EXIT_PASS);
        }
        if global.json {
            let names: Vec<&str> = PAGES.iter().map(|(name, _)| *name).collect();
            println!("{}", serde_json::json!({"ok": true, "pages": names}));
        } else {
            println!("pages:");
            for (name, text) in PAGES {
                let first = text
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .trim_start_matches("# ")
                    .to_string();
                println!("  {name:<10} {first}");
            }
            println!();
            println!("read one with: blood-anything guide <page>");
        }
        return Ok(EXIT_PASS);
    }
    let page = args.page.as_deref().unwrap_or("loop");
    let Some((_, text)) = PAGES.iter().find(|(name, _)| *name == page) else {
        eprintln!("error: no page {page:?}; pages: loop, blood, errors, porting");
        return Ok(EXIT_USAGE);
    };
    if global.json {
        println!("{}", serde_json::json!({"ok": true, "page": page, "text": text}));
    } else {
        print!("{text}");
    }
    Ok(EXIT_PASS)
}
