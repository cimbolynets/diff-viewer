//! Puts together the syntaxes that `highlight.rs` includes: bat's collection, from two-face, and
//! those in `syntaxes/`.
//!
//! Some of bat's have no license, or the GPL, so an app under the MIT license can't be given to
//! others with them inside. They are taken out of the data itself: no build contains them.

use serde_json::{Value, json};
use std::path::Path;
use syntect::parsing::{SyntaxDefinition, SyntaxSetBuilder};

/// What is taken out, each with the scope of the syntax that others which embed it use instead.
const LEFT_OUT: &[(&str, Option<&str>)] = &[
    // GPL 3.0.
    ("Authorized Keys", None),
    ("Known Hosts", None),
    ("Private Key", None),
    ("SSH Common", None),
    ("SSH Config", None),
    ("SSH Crypto", None),
    ("SSHD Config", None),
    // No license.
    ("F#", None),
    ("Fortran (Fixed Form)", None),
    ("Fortran (Modern)", None),
    ("Fortran Namelist", None),
    ("GFortran Build Results", None),
    ("HTML (Jinja2)", None),
    ("INI", Some("source.ini")),
    ("Jinja2", Some("source.jinja2")),
    ("Less", Some("source.scss")),
    ("OpenMP (Fortran)", None),
    ("Racket", None),
    ("Todo.txt", None),
    ("Verilog", None),
];

fn main() {
    let own = Path::new("syntaxes");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", own.display());

    let all = two_face::syntax::extra_newlines().into_builder();
    let names: Vec<&str> = all.syntaxes().iter().map(|s| s.name.as_str()).collect();
    for (name, _) in LEFT_OUT {
        assert!(names.contains(name), "two-face has no syntax called {name}");
    }
    // Syntaxes refer to each other by number: what each one's becomes, or what is used instead.
    let mut kept = 0;
    let numbers: Vec<Result<usize, Option<&str>>> = names
        .iter()
        .map(|name| match LEFT_OUT.iter().find(|l| l.0 == *name) {
            Some((_, instead)) => Err(*instead),
            None => {
                kept += 1;
                Ok(kept - 1)
            }
        })
        .collect();

    let mut set = SyntaxSetBuilder::new();
    for (syntax, number) in all.syntaxes().iter().zip(&numbers) {
        if number.is_ok() {
            let mut syntax = serde_json::to_value(syntax).expect("a syntax");
            renumber(&mut syntax, &numbers);
            set.add(serde_json::from_value(syntax).expect("a syntax"));
        }
    }
    let mut files: Vec<_> = own.read_dir().expect("the syntaxes").map(|f| f.expect("a file").path()).collect();
    files.sort();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a syntax");
        set.add(SyntaxDefinition::load_from_str(&text, true, None).unwrap_or_else(|e| panic!("{}: {e}", file.display())));
    }
    let out = std::env::var_os("OUT_DIR").expect("set by Cargo");
    syntect::dumps::dump_to_uncompressed_file(&set.build(), Path::new(&out).join("syntaxes.bin")).expect("written");
}

/// Points all references in `value`, part of a syntax, to where the syntaxes are among the kept ones.
fn renumber(value: &mut Value, numbers: &[Result<usize, Option<&str>>]) {
    let number = |id: &Value| numbers[id["syntax_index"].as_u64().expect("a number") as usize];
    if let Some(Err(instead)) = value.get("Direct").map(number) {
        let scope = instead.expect("a syntax that is kept embeds one that isn't: name another to use instead");
        *value = json!({ "ByScope": { "scope": scope, "sub_context": null, "with_escape": false } });
        return;
    }
    if value.get("syntax_index").is_some() {
        value["syntax_index"] = json!(number(value).expect("a reference within a syntax"));
        return;
    }
    match value {
        Value::Array(all) => all.iter_mut().for_each(|v| renumber(v, numbers)),
        Value::Object(all) => all.values_mut().for_each(|v| renumber(v, numbers)),
        _ => {}
    }
}
