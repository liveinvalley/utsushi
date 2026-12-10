//! Fails if a function of a Verus-checked crate would be skipped by Verus.
//!
//! In the attribute form, Verus verifies a function only if it is inside
//! `verus!`, or carries `#[verus_spec]` or `#[verus_verify]`, or sits in an
//! `impl` or `trait` block that carries `#[verus_verify]`. Any other function
//! is skipped without a message. This tool lists every such function.
//!
//! Measured with Verus 0.2026.12.06 (`docs/p1/attr-form-trial.md`):
//! - functions and closures nested in a verified function are verified with it;
//! - a type declared without `#[verus_verify]` and used by verified code is
//!   rejected by Verus itself, so types need no check here.
//!
//! The tool walks the module tree from each crate root, as rustc does. Items
//! and modules under a `cfg` that names only `test`, `kani` or `fuzzing` are
//! not compiled by Verus and are not checked. Files listed in the allowlist
//! (one repository-relative path per line, `#` comments) are not checked.
//!
//! Usage: `verus-coverage <allowlist> <crate root>...`. Exit status 1 if any
//! function would be skipped, 2 on a read, parse or module-path error.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use syn::{Attribute, ImplItem, Item, Meta, TraitItem};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(allowlist) = args.next() else {
        eprintln!("usage: verus-coverage <allowlist> <crate root>...");
        return ExitCode::from(2);
    };
    let allowed: Vec<PathBuf> = match std::fs::read_to_string(&allowlist) {
        Ok(text) => text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(PathBuf::from)
            .collect(),
        Err(e) => {
            eprintln!("{allowlist}: {e}");
            return ExitCode::from(2);
        }
    };

    let mut report = Report::default();
    for root in args {
        walk_file(Path::new(&root), true, &allowed, &mut report);
    }
    for line in &report.skipped {
        println!("{line}");
    }
    if !report.errors.is_empty() {
        for line in &report.errors {
            eprintln!("{line}");
        }
        ExitCode::from(2)
    } else if !report.skipped.is_empty() {
        eprintln!(
            "check failed: {} function(s) outside `verus!` with no #[verus_spec] or #[verus_verify]",
            report.skipped.len()
        );
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

#[derive(Default)]
struct Report {
    skipped: Vec<String>,
    errors: Vec<String>,
}

/// Checks one file and the files of its `mod name;` declarations.
/// `owns_dir` is true for crate roots and `mod.rs`, whose submodules sit next
/// to them; for `name.rs` they sit in `name/`.
fn walk_file(path: &Path, owns_dir: bool, allowed: &[PathBuf], report: &mut Report) {
    let display = path.display();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            report.errors.push(format!("{display}: {e}"));
            return;
        }
    };
    let file = match syn::parse_file(&text) {
        Ok(file) => file,
        Err(e) => {
            let at = e.span().start();
            report
                .errors
                .push(format!("{display}:{}:{}: {e}", at.line, at.column + 1));
            return;
        }
    };
    let dir = if owns_dir {
        path.parent().map(Path::to_path_buf).unwrap_or_default()
    } else {
        path.with_extension("")
    };
    let checked = !allowed.iter().any(|a| a == path);
    walk_items(&file.items, path, &dir, checked, allowed, report);
}

fn walk_items(
    items: &[Item],
    path: &Path,
    dir: &Path,
    checked: bool,
    allowed: &[PathBuf],
    report: &mut Report,
) {
    for (line, name) in unverified(items) {
        if checked {
            report.skipped.push(format!(
                "{}:{line}: `{name}` is outside `verus!` and has no #[verus_spec] or #[verus_verify]",
                path.display()
            ));
        }
    }
    for item in items {
        let Item::Mod(module) = item else { continue };
        if not_for_verus(&module.attrs) {
            continue;
        }
        if module.attrs.iter().any(|a| a.path().is_ident("path")) {
            report.errors.push(format!(
                "{}: module `{}` uses #[path], which this tool does not follow",
                path.display(),
                module.ident
            ));
            continue;
        }
        let name = module.ident.to_string();
        match &module.content {
            // Inline module: its own `mod name;` files sit in `dir/name/`.
            Some((_, inner)) => walk_items(inner, path, &dir.join(&name), checked, allowed, report),
            None => {
                let flat = dir.join(format!("{name}.rs"));
                let nested = dir.join(&name).join("mod.rs");
                if flat.is_file() {
                    walk_file(&flat, false, allowed, report);
                } else if nested.is_file() {
                    walk_file(&nested, true, allowed, report);
                } else {
                    report.errors.push(format!(
                        "{}: no file for module `{name}` ({} or {})",
                        path.display(),
                        flat.display(),
                        nested.display()
                    ));
                }
            }
        }
    }
}

/// Line and name of each function directly in `items` (not in submodules)
/// that Verus would skip.
fn unverified(items: &[Item]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut check = |attrs: &[Attribute], ident: &syn::Ident| {
        if !not_for_verus(attrs) && !marked(attrs) {
            found.push((ident.span().start().line, ident.to_string()));
        }
    };
    for item in items {
        match item {
            Item::Fn(f) => check(&f.attrs, &f.sig.ident),
            Item::Impl(block) if !not_for_verus(&block.attrs) && !marked(&block.attrs) => {
                for inner in &block.items {
                    if let ImplItem::Fn(f) = inner {
                        check(&f.attrs, &f.sig.ident);
                    }
                }
            }
            Item::Trait(block) if !not_for_verus(&block.attrs) && !marked(&block.attrs) => {
                for inner in &block.items {
                    if let TraitItem::Fn(f) = inner {
                        check(&f.attrs, &f.sig.ident);
                    }
                }
            }
            // `verus!` blocks are macro items: their content is verified.
            // Modules are walked by `walk_items`.
            _ => {}
        }
    }
    found
}

/// True if an attribute marks the item for Verus.
fn marked(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path()
            .segments
            .last()
            .is_some_and(|s| s.ident == "verus_spec" || s.ident == "verus_verify")
    })
}

/// True if a `cfg` limits the item to tests, Kani or fuzzing: `cfg(test)`, or
/// `cfg(any(...))` naming only those.
fn not_for_verus(attrs: &[Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") && a.parse_args::<Meta>().is_ok_and(|m| only_tooling(&m)))
}

fn only_tooling(meta: &Meta) -> bool {
    match meta {
        Meta::Path(p) => ["test", "kani", "fuzzing"].iter().any(|n| p.is_ident(n)),
        Meta::List(list) if list.path.is_ident("any") => list
            .parse_args_with(syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated)
            .is_ok_and(|inner| !inner.is_empty() && inner.iter().all(only_tooling)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::unverified;

    fn names(source: &str) -> Vec<String> {
        let file = syn::parse_file(source).expect("test source parses");
        unverified(&file.items)
            .into_iter()
            .map(|(_, n)| n)
            .collect()
    }

    #[test]
    fn reports_unmarked_functions_and_methods() {
        let found = names(
            "fn free() {}
             impl S { fn method(&self) {} }
             impl T for S { fn t(&self) {} }
             trait U { fn u(&self); }
             #[cfg(any(test, windows))] fn mixed_cfg() {}",
        );
        assert_eq!(found, ["free", "method", "t", "u", "mixed_cfg"]);
    }

    #[test]
    fn accepts_marked_items_and_verus_blocks() {
        let found = names(
            "#[verus_spec] fn a() { fn nested() {} }
             #[verus_spec(r => ensures r == 1)] fn b() -> u32 { 1 }
             #[verus_verify] impl S { fn m(&self) {} }
             impl S { #[verus_verify(spinoff_prover)] fn n(&self) {} }
             #[verus_verify] trait U { fn u(&self); }
             verus! { fn inside() {} }
             #[cfg(kani)] fn harness() {}
             #[cfg(any(test, kani, fuzzing))] impl S { fn for_tests() {} }",
        );
        assert!(found.is_empty(), "{found:?}");
    }
}
