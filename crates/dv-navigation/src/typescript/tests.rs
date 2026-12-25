use super::TypeScript;
use crate::testing::{Sandbox, ask, commit_all, git, places, write};
use crate::{Action, Note, Preparation, Provider, Results};
use std::path::{Path, PathBuf};

struct Project {
    _sandbox: Sandbox,
    root: PathBuf,
    provider: TypeScript,
}

impl Project {
    fn new(files: &[(&str, &str)]) -> Project {
        let sandbox = Sandbox::new();
        let root = sandbox.init("repo");
        for (path, text) in files {
            write(&root, path, text.as_bytes());
        }
        Project { _sandbox: sandbox, root, provider: TypeScript::default() }
    }

    fn at(&mut self, rev: Option<&str>, path: &str, line: &str, action: Action) -> Results {
        let text = match rev {
            Some(rev) => git(&self.root, &["show", &format!("{rev}:{path}")]),
            None => std::fs::read_to_string(self.root.join(path)).unwrap(),
        };
        self.provider.query(&ask(&self.root, rev, path, &text, line, action)).unwrap()
    }

    fn definition(&mut self, path: &str, line: &str) -> Vec<String> {
        places(&self.at(None, path, line, Action::Definition).definitions)
    }

    fn references(&mut self, path: &str, line: &str) -> Vec<String> {
        places(&self.at(None, path, line, Action::References).references)
    }
}

fn link(root: &Path, from: &str, to: &str) {
    let from = root.join(from);
    std::fs::create_dir_all(from.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(to, from).unwrap();
}

#[test]
fn members_of_the_same_name_are_told_apart() {
    let mut p = Project::new(&[
        ("src/jobs.ts", "export class Job { run() {} }\nexport class Timer { run() {} }\nexport const run = () => {};\n"),
        ("src/use.tsx", "import { Job, Timer, run } from './jobs';\nconst job = new Job();\njob.run();\nnew Timer().run();\nrun();\n"),
    ]);
    assert_eq!(p.definition("src/use.tsx", "job.r‸un()"), ["src/jobs.ts:1 run"]);
    assert_eq!(p.definition("src/use.tsx", "new Timer().‸run()"), ["src/jobs.ts:2 run"]);
    assert_eq!(p.references("src/jobs.ts", "class Timer { ‸run"), ["src/use.tsx:4 run"]);
    assert_eq!(p.references("src/use.tsx", "job.‸run()"), ["src/use.tsx:3 run"]);
}

#[test]
fn each_revision_is_read_as_it_was() {
    let mut p = Project::new(&[("a.ts", "export function old() {}\n"), ("b.ts", "import { old } from './a';\nold();\n")]);
    let first = commit_all(&p.root, "first", 1_700_000_000);
    write(&p.root, "a.ts", b"// moved\n\nexport function renamed() {}\n");
    write(&p.root, "b.ts", b"import { renamed } from './a';\nrenamed();\n");
    let second = commit_all(&p.root, "second", 1_700_000_001);
    write(&p.root, "a.ts", b"export function renamed() {}\n");

    for _ in 0..2 {
        assert_eq!(places(&p.at(Some(&first), "b.ts", "‸old();", Action::Definition).definitions), ["a.ts:1 old"]);
        assert_eq!(places(&p.at(Some(&second), "b.ts", "‸renamed();", Action::Definition).definitions), ["a.ts:3 renamed"]);
        assert_eq!(p.definition("b.ts", "‸renamed();"), ["a.ts:1 renamed"]);
    }
    // An edit since the last lookup counts, and a line that isn't there any more has no answer.
    let stale = ask(&p.root, None, "b.ts", "import { renamed } from './a';\nrenamed();\n", "‸renamed();", Action::Definition);
    write(&p.root, "a.ts", b"\n\n\n\nexport function renamed() {}\n");
    assert_eq!(places(&p.provider.query(&stale).unwrap().definitions), ["a.ts:5 renamed"]);
    write(&p.root, "b.ts", b"// gone\n// gone\n");
    let gone = p.provider.query(&stale).unwrap();
    assert!(gone.definitions.is_empty() && gone.note.is_some());
}

#[test]
fn definitions_between_references_and_edits_do_not_mix_them_up() {
    let mut p = Project::new(&[
        ("a.ts", "export class A { run() {} }\nexport class B { run() {} }\n"),
        ("b.ts", "import {A} from './a';\nnew A().run();\n"),
        ("c.ts", "import {A} from './a';\nnew A().run();\n"),
    ]);
    let rev = commit_all(&p.root, "before", 1_700_000_000);
    for (name, want) in [("A", vec!["b.ts:2 run", "c.ts:2 run"]), ("B", vec!["b.ts:2 run"])] {
        write(&p.root, "c.ts", format!("import {{{name}}} from './a';\nnew {name}().run();\n").as_bytes());
        assert_eq!(p.references("b.ts", ".‸run()"), want);
        assert_eq!(p.definition("b.ts", ".‸run()"), ["a.ts:1 run"]);
        assert_eq!(p.references("b.ts", ".‸run()"), want);
    }
    let then = p.at(Some(&rev), "b.ts", ".‸run()", Action::References);
    assert_eq!(places(&then.references), ["b.ts:2 run", "c.ts:2 run"]);
    assert_eq!(p.references("b.ts", ".‸run()"), ["b.ts:2 run"]);
}

/// Two packages that refer to nothing of each other, and one name in both.
const APART: &[(&str, &str)] = &[
    ("one/tsconfig.json", r#"{"compilerOptions":{"strict":true},"exclude":["**/*.spec.ts"]}"#),
    ("one/a.ts", "export function run() {}\n"),
    ("one/b.ts", "import {run} from './a';\nrun();\n"),
    ("one/c.ts", "import {run} from './a';\nrun();\nexport const other = 1;\n"),
    ("one/d.ts", "import {other} from './c';\nother;\n"),
    ("one/d.spec.ts", "import {other} from './c';\nother;\n"),
    ("two/tsconfig.json", r#"{"compilerOptions":{"strict":false}}"#),
    ("two/a.ts", "export function run() {}\n"),
    ("two/b.ts", "import {run} from './a';\nrun();\n"),
];

const OTHER: [&str; 4] = ["one/d.spec.ts:1 other", "one/d.spec.ts:2 other", "one/d.ts:1 other", "one/d.ts:2 other"];

#[test]
fn what_was_read_is_kept_for_the_next_question() {
    let mut p = Project::new(APART);
    let ask = |p: &mut Project| {
        assert_eq!(p.definition("one/b.ts", "‸run();"), ["one/a.ts:1 run"]);
        assert_eq!(p.definition("one/a.ts", "function ‸run"), ["one/a.ts:1 run"]);
        assert_eq!(p.references("one/b.ts", "‸run();"), ["one/b.ts:1 run", "one/b.ts:2 run", "one/c.ts:1 run", "one/c.ts:2 run"]);
        assert_eq!(p.references("one/d.ts", "‸other;"), OTHER);
        assert_eq!(p.definition("two/b.ts", "‸run();"), ["two/a.ts:1 run"]);
        assert_eq!(p.references("two/b.ts", "‸run();"), ["two/b.ts:1 run", "two/b.ts:2 run"]);
    };
    ask(&mut p);
    let built = p.provider.built();
    ask(&mut p);
    ask(&mut p);
    assert_eq!(p.provider.built(), built, "nothing changed, so nothing is put together again");
    // One edit is read once, by each that has the file.
    write(&p.root, "one/b.ts", b"import {run} from './a';\n\nrun();\n");
    assert_eq!(p.references("one/a.ts", "function ‸run"), ["one/b.ts:1 run", "one/b.ts:3 run", "one/c.ts:1 run", "one/c.ts:2 run"]);
    assert_eq!(p.definition("one/b.ts", "‸run();"), ["one/a.ts:1 run"]);
    assert_eq!(p.definition("one/b.ts", "‸run();"), ["one/a.ts:1 run"]);
    assert_eq!(p.provider.built(), built + 2);
}

#[test]
fn a_file_that_comes_or_goes_counts() {
    let mut p = Project::new(APART);
    assert_eq!(p.references("one/b.ts", "‸run();").len(), 4);
    write(&p.root, "one/new.ts", b"import {run} from './a';\nrun();\n");
    assert_eq!(p.references("one/b.ts", "‸run();").len(), 6);
    assert_eq!(p.definition("one/new.ts", "‸run();"), ["one/a.ts:1 run"]);
    std::fs::remove_file(p.root.join("one/c.ts")).unwrap();
    assert_eq!(p.references("one/b.ts", "‸run();").len(), 4);
    assert_eq!(p.definition("one/d.ts", "import {‸other}"), [""; 0]);
}

#[test]
fn a_prepared_project_answers_the_same_without_putting_it_together() {
    let mut p = Project::new(APART);
    let rev = commit_all(&p.root, "first", 1_700_000_000);
    for rev in [None, Some(rev.as_str())] {
        let what = Preparation {
            root: p.root.clone(),
            rev: rev.map(str::to_owned),
            paths: ["gone.ts", "readme.md", "one/b.ts", "two/b.ts", "one/d.ts"].map(str::to_owned).to_vec(),
        };
        let parts = (0..).take_while(|&part| p.provider.prepare(&what, part).unwrap()).count() + 1;
        assert_eq!(parts, 3, "both projects, and the uses in the first one's");
        let built = p.provider.built();
        assert_eq!(places(&p.at(rev, "one/d.ts", "‸other;", Action::References).references), OTHER);
        for (path, line, want) in [("one/b.ts", "‸run();", "one/a.ts:1 run"), ("one/d.ts", "‸other;", "one/c.ts:3 other"), ("two/b.ts", "‸run();", "two/a.ts:1 run")] {
            assert_eq!(places(&p.at(rev, path, line, Action::Definition).definitions), [want]);
        }
        assert_eq!(p.provider.built(), built, "{rev:?}");
    }
}

#[test]
fn copies_of_an_installed_package_do_not_undo_what_was_read() {
    let mut p = Project::new(&[
        ("package.json", r#"{"name":"app"}"#),
        (".gitignore", "node_modules\n"),
        ("a.ts", "import {one} from 'one';\nimport {two} from 'two';\none.same; two.same;\nexport const here = 1;\nhere;\n"),
    ]);
    for (package, of) in [("one", "one"), ("two", "two")] {
        let at = format!("node_modules/{package}");
        write(&p.root, &format!("{at}/package.json"), format!(r#"{{"name":"{package}","version":"1.0.0","types":"index.d.ts"}}"#).as_bytes());
        write(&p.root, &format!("{at}/index.d.ts"), format!("import {{Same}} from 'same';\nexport const {of}: Same;\n").as_bytes());
        write(&p.root, &format!("{at}/node_modules/same/package.json"), br#"{"name":"same","version":"2.0.0","types":"index.d.ts"}"#);
        write(&p.root, &format!("{at}/node_modules/same/index.d.ts"), b"export interface Same { same: number }\n");
    }
    assert_eq!(p.definition("a.ts", "‸here;"), ["a.ts:4 here"]);
    let built = p.provider.built();
    for _ in 0..3 {
        assert_eq!(p.definition("a.ts", "‸here;"), ["a.ts:4 here"]);
    }
    assert_eq!(p.provider.built(), built);
    // One that really is another counts.
    write(&p.root, "node_modules/two/index.d.ts", b"export const two: { same: string };\n");
    assert_eq!(p.definition("a.ts", "‸here;"), ["a.ts:4 here"]);
    assert_eq!(p.provider.built(), built + 1);
}

#[test]
fn node16_in_a_commonjs_package_follows_imports_without_extensions() {
    let mut p = Project::new(&[
        ("tsconfig.json", r#"{"compilerOptions":{"module":"node16","moduleResolution":"node16"}}"#),
        ("package.json", r#"{"type":"commonjs"}"#),
        ("a.ts", "export class A { run() {} }\n"),
        ("b.ts", "import {A} from './a';\nnew A().run();\n"),
    ]);
    assert_eq!(p.definition("b.ts", ".‸run()"), ["a.ts:1 run"]);
}

#[test]
fn it_is_said_when_a_source_was_too_large_to_search() {
    let text = "export function run() {}\nrun();\n";
    let mut p = Project::new(&[("a.ts", text)]);
    assert!(!p.at(None, "a.ts", "‸run();", Action::References).incomplete);
    write(&p.root, "large.ts", &vec![b' '; 4 * 1024 * 1024 + 1]);
    let found = p.at(None, "a.ts", "‸run();", Action::References);
    assert_eq!((places(&found.references), found.incomplete), (vec!["a.ts:2 run".to_owned()], true));
    assert!(!p.at(None, "a.ts", "‸run();", Action::Definition).incomplete);
}

#[test]
fn columns_are_bytes_of_the_displayed_line() {
    let mut p = Project::new(&[
        ("a.ts", "/* 🦀 é */ export const größe = 1; export const $x = '𝒳';\r\n"),
        ("b.ts", "import { größe, $x } from './a';\r\nconst 名 = '🦀' + größe + $x;\r\n"),
    ]);
    let found = p.at(None, "b.ts", "'🦀' + grö‸ße + $x", Action::Definition);
    assert_eq!(places(&found.definitions), ["a.ts:1 größe"]);
    assert_eq!(found.definitions[0].text, "/* 🦀 é */ export const größe = 1; export const $x = '𝒳';");
    assert_eq!(p.definition("b.ts", "größe + ‸$x"), ["a.ts:1 $x"]);
    assert_eq!(p.references("a.ts", "const g‸röße"), ["b.ts:1 größe", "b.ts:2 größe"]);
}

#[test]
fn the_configured_paths_of_the_project_a_file_belongs_to_apply() {
    // As `npm create vite` lays it out: the root only refers to the projects.
    let mut p = Project::new(&[
        ("tsconfig.json", r#"{ "files": [], "references": [{ "path": "./tsconfig.app.json" }, { "path": "./tsconfig.node.json" }] }"#),
        ("tsconfig.base.json", "{ \"compilerOptions\": { \"jsx\": \"react-jsx\", /* why not */ \"strict\": true, }, }"),
        ("tsconfig.app.json", r#"{ "extends": "./tsconfig.base.json", "compilerOptions": { "paths": { "@/*": ["./src/*"] } }, "include": ["src"] }"#),
        ("tsconfig.node.json", r#"{ "include": ["vite.config.ts"] }"#),
        ("src/lib/math.ts", "export const add = (a: number, b: number) => a + b;\n"),
        ("src/app.tsx", "import { add } from '@/lib/math';\nexport const App = () => <b>{add(1, 2)}</b>;\n"),
        ("src/main.tsx", "import { App } from '@/app';\nexport const main = <App />;\n"),
        ("vite.config.ts", "export default {};\n"),
    ]);
    assert_eq!(p.definition("src/app.tsx", "{‸add(1, 2)}"), ["src/lib/math.ts:1 add"]);
    assert_eq!(p.references("src/lib/math.ts", "const ‸add"), ["src/app.tsx:1 add", "src/app.tsx:2 add"]);
    assert_eq!(p.definition("src/main.tsx", "<‸App />"), ["src/app.tsx:2 App"]);
}

#[test]
fn base_url_of_older_projects_applies() {
    let mut p = Project::new(&[
        ("tsconfig.json", r#"{ "compilerOptions": { "baseUrl": "src", "moduleResolution": "node" } }"#),
        ("src/lib/math.ts", "export const add = 1;\n"),
        ("src/app.ts", "import { add } from 'lib/math';\nadd;\n"),
    ]);
    assert_eq!(p.definition("src/app.ts", "‸add;"), ["src/lib/math.ts:1 add"]);
}

#[test]
fn packages_of_the_same_repository_lead_to_their_sources() {
    let mut p = Project::new(&[
        ("package.json", r#"{ "private": true, "workspaces": ["packages/*"] }"#),
        ("packages/core/package.json", r#"{ "name": "@acme/core", "main": "./dist/index.js", "types": "./dist/index.d.ts",
            "exports": { ".": { "types": "./dist/index.d.ts", "import": "./dist/index.js" }, "./math": "./dist/math/index.js" } }"#),
        ("packages/core/tsconfig.json", r#"{ "include": ["src"] }"#),
        ("packages/core/src/index.ts", "export class Core { start() {} }\n"),
        ("packages/core/src/math/index.ts", "export const add = 1;\n"),
        ("packages/app/package.json", r#"{ "name": "@acme/app" }"#),
        ("packages/app/tsconfig.json", r#"{ "include": ["src"] }"#),
        ("packages/app/src/main.ts", "import { Core } from '@acme/core';\nimport { add } from '@acme/core/math';\nnew Core().start();\nadd;\n"),
    ]);
    assert_eq!(p.definition("packages/app/src/main.ts", "new Core().‸start()"), ["packages/core/src/index.ts:1 start"]);
    assert_eq!(p.definition("packages/app/src/main.ts", "‸add;"), ["packages/core/src/math/index.ts:1 add"]);
    // From where it is defined, a use in another package is found too.
    assert_eq!(p.references("packages/core/src/index.ts", "{ ‸start() {} }"), ["packages/app/src/main.ts:3 start"]);
    assert_eq!(
        p.references("packages/core/src/index.ts", "class ‸Core"),
        ["packages/app/src/main.ts:1 Core", "packages/app/src/main.ts:3 Core"]
    );
}

#[test]
fn installed_dependencies_give_types_but_no_places() {
    let mut p = Project::new(&[
        (".gitignore", "node_modules\n"),
        ("node_modules/.pnpm/box@1/node_modules/box/package.json", r#"{ "name": "box", "types": "index.d.ts" }"#),
        ("node_modules/.pnpm/box@1/node_modules/box/index.d.ts", "export declare function box<T>(value: T): { open(): T };\n"),
        ("user.ts", "export class User { name = ''; }\nexport class Pet { name = ''; }\n"),
        ("main.ts", "import { box } from 'box';\nimport { User } from './user';\nbox(new User()).open().name;\n"),
    ]);
    link(&p.root, "node_modules/box", ".pnpm/box@1/node_modules/box");
    let head = commit_all(&p.root, "all", 1_700_000_000);
    for rev in [None, Some(head.as_str())] {
        assert_eq!(places(&p.at(rev, "main.ts", "open().‸name", Action::Definition).definitions), ["user.ts:1 name"]);
        assert_eq!(places(&p.at(rev, "user.ts", "class User { ‸name", Action::References).references), ["main.ts:3 name"]);
        let outside = p.at(rev, "main.ts", "‸box(new", Action::Definition);
        assert!(outside.definitions.is_empty());
        assert_eq!(outside.note, Some(Note::Outside("box".into())));
    }
}

#[test]
fn dependencies_linked_from_another_worktree_give_types() {
    let mut p = Project::new(&[
        (".gitignore", "node_modules\n"),
        ("user.ts", "export class User { name = ''; }\nexport class Pet { name = ''; }\n"),
        ("main.ts", "import { box } from 'box';\nimport { User } from './user';\nbox(new User()).open().name;\n"),
    ]);
    let other = p._sandbox.join("other");
    write(&other, "node_modules/box/index.d.ts", b"export declare function box<T>(value: T): { open(): T };\n");
    link(&p.root, "node_modules", "../other/node_modules");
    assert_eq!(p.definition("main.ts", "open().‸name"), ["user.ts:1 name"]);
    let outside = p.at(None, "main.ts", "‸box(new", Action::Definition);
    assert!(outside.definitions.is_empty());
    assert_eq!(outside.note, Some(Note::Outside("box".into())));
}

#[test]
fn a_dependency_link_out_of_node_modules_reads_the_repository_not_the_disk() {
    let mut p = Project::new(&[
        (".gitignore", "node_modules\ndist\n"),
        ("packages/core/package.json", r#"{ "name": "core", "types": "dist/index.d.ts" }"#),
        ("packages/core/src/index.ts", "export const value = 1;\n"),
        ("packages/app/main.ts", "import { value } from 'core';\nvalue;\n"),
    ]);
    // Built earlier, from something else.
    write(&p.root, "packages/core/dist/index.d.ts", b"export declare const other: 1;\n");
    link(&p.root, "packages/app/node_modules/core", "../../core");
    assert_eq!(p.definition("packages/app/main.ts", "‸value;"), ["packages/core/src/index.ts:1 value"]);
}

#[test]
fn scripts_and_commonjs_are_not_one_big_scope() {
    let mut p = Project::new(&[
        ("a/tool.js", "function main() {}\nmain();\nmodule.exports = { main };\n"),
        ("b/tool.js", "function main() {}\nmain();\n"),
        ("c.js", "const { main } = require('./a/tool');\nmain();\n"),
    ]);
    assert_eq!(p.definition("b/tool.js", "‸main();"), ["b/tool.js:1 main"]);
    assert_eq!(p.references("b/tool.js", "function ‸main"), ["b/tool.js:2 main"]);
    assert_eq!(p.definition("c.js", "‸main();"), ["a/tool.js:1 main"]);
}

#[test]
fn what_is_not_a_name_has_no_answer() {
    let mut p = Project::new(&[("a.ts", "const greeting = 'hello';\n// hello greeting\nconst n: string = `${greeting}`;\n")]);
    for line in ["'hel‸lo'", "// hello gree‸ting"] {
        let r = p.at(None, "a.ts", line, Action::Definition);
        assert!(r.definitions.is_empty() && r.note.is_some(), "{line}: {r:?}");
    }
    assert_eq!(p.definition("a.ts", "`${gree‸ting}`"), ["a.ts:1 greeting"]);
    // A part of a name is another name.
    let mut part = ask(&p.root, None, "a.ts", "const greeting = 'hello';\n", "const gree‸ting", Action::Definition);
    part.symbol = "greet".into();
    assert_eq!(p.provider.query(&part).unwrap().note, Some(Note::Because("Not a name".into())));
}

#[test]
fn a_definition_is_the_declaration_not_the_import() {
    let mut p = Project::new(&[
        ("impl.ts", "export default function make() {}\nexport interface Shape { area: number }\n"),
        ("index.ts", "export { default as make } from './impl';\nexport * from './impl';\n"),
        ("use.ts", "import { make, type Shape } from './index';\nmake();\nconst s: Shape = { area: 1 };\n"),
    ]);
    assert_eq!(p.definition("use.ts", "‸make();"), ["impl.ts:1 make"]);
    assert_eq!(p.definition("use.ts", "const s: ‸Shape"), ["impl.ts:2 Shape"]);
    assert_eq!(p.definition("use.ts", "{ ‸area: 1 }"), ["impl.ts:2 area"]);
}

#[test]
fn uses_under_another_name_are_found_wherever_they_are() {
    let mut p = Project::new(&[
        ("lib/index.ts", "export default function make() {}\nexport const one = 1;\n"),
        ("barrel.ts", "export { one as uno } from './lib';\nexport { default as build } from './lib';\n"),
        ("a.ts", "import anything from './lib';\nanything();\n"),
        ("b.ts", "import { uno, build } from './barrel';\nuno;\nbuild();\n"),
        ("c.ts", "const one = 2;\none;\nfunction make() {}\nmake();\n"),
        ("lib/near.ts", "import near from '.';\nnear();\n"),
    ]);
    assert_eq!(p.references("lib/index.ts", "const ‸one"), ["b.ts:1 uno", "b.ts:2 uno", "barrel.ts:1 one", "barrel.ts:1 uno"]);
    assert_eq!(
        p.references("lib/index.ts", "function ‸make"),
        [
            "a.ts:1 anything", "a.ts:2 anything", "b.ts:1 build", "b.ts:3 build", "barrel.ts:2 build", "barrel.ts:2 default",
            "lib/near.ts:1 near", "lib/near.ts:2 near",
        ]
    );
    // The same, from a use.
    assert_eq!(p.references("a.ts", "‸anything();").len(), 8);
    assert_eq!(p.definition("a.ts", "‸anything();"), ["lib/index.ts:1 make"]);
}

#[test]
fn names_taken_from_a_dynamic_import_are_followed() {
    let mut p = Project::new(&[
        ("config.ts", "export const load = () => 1;\n"),
        ("cli.ts", "async function run() {\n  const { load } = await import('./config');\n  load();\n}\n"),
        ("other.ts", "const { load: read } = await import('./config');\nread();\nconst load = 1;\nload;\n"),
    ]);
    let all = ["cli.ts:2 load", "cli.ts:3 load", "other.ts:1 load", "other.ts:1 read", "other.ts:2 read"];
    assert_eq!(p.references("config.ts", "const ‸load"), all);
}

#[test]
fn the_module_of_an_import_is_a_place_too() {
    let mut p = Project::new(&[("lib/math.ts", "export const add = 1;\n"), ("a.ts", "import { add } from './lib/math';\nimport './gone';\nimport { x } from 'left-pad';\nx;\n")]);
    assert_eq!(p.definition("a.ts", "'./lib/ma‸th'"), ["lib/math.ts:1 "]);
    let note = |p: &mut Project, line: &str| p.at(None, "a.ts", line, Action::Definition).note;
    assert_eq!(note(&mut p, "'./go‸ne'"), Some(Note::Because("Can't find ./gone".into())));
    assert_eq!(note(&mut p, "‸x;"), Some(Note::Because("Can't find left-pad".into())));
}

#[test]
fn the_definition_comes_with_the_references() {
    let mut p = Project::new(&[
        ("a.ts", "export interface Shape { area(): number }\nexport class Square implements Shape { area() { return 1 } }\n"),
        ("b.ts", "import { Shape } from './a';\nexport const f = (s: Shape) => s.area();\n"),
        ("old.ts", "export function f(a: string): void;\nexport function f(a: number): void;\nexport function f() {}\nf(1);\n"),
    ]);
    let r = p.at(None, "b.ts", "s.‸area()", Action::References);
    assert_eq!(places(&r.definitions), ["a.ts:1 area", "a.ts:2 area"]);
    assert_eq!(places(&r.references), ["b.ts:2 area"]);
    let r = p.at(None, "old.ts", "‸f(1);", Action::References);
    assert_eq!(places(&r.references), ["old.ts:4 f"]);
}

#[test]
fn private_members_are_names() {
    let mut p = Project::new(&[("a.ts", "class A {\n  #x = 1;\n  get() { return this.#x; }\n}\n")]);
    assert_eq!(p.definition("a.ts", "this.#‸x"), ["a.ts:2 #x"]);
}

#[test]
fn tracked_dependencies_come_from_the_commit() {
    let mut p = Project::new(&[
        ("main.ts", "import { value } from 'box';\nvalue;\n"),
        ("node_modules/box/index.d.ts", "export declare const value: number;\n"),
    ]);
    let head = commit_all(&p.root, "box", 1_700_000_000);
    write(&p.root, "node_modules/box/index.d.ts", b"\nexport declare const value: string;\n");
    let lookup = |p: &mut Project| places(&p.at(Some(&head), "main.ts", "‸value;", Action::Definition).definitions);
    assert_eq!(lookup(&mut p), ["node_modules/box/index.d.ts:1 value"]);
    std::fs::rename(p.root.join("node_modules"), p._sandbox.join("elsewhere")).unwrap();
    link(&p.root, "node_modules", "../elsewhere");
    p.provider = TypeScript::default();
    assert_eq!(lookup(&mut p), ["node_modules/box/index.d.ts:1 value"]);
}

#[test]
fn globals_belong_to_their_project_in_either_order() {
    for order in [["web", "api"], ["api", "web"]] {
        let mut p = Project::new(&[
            ("web/tsconfig.json", "{}"), ("api/tsconfig.json", "{}"),
            ("web/global.d.ts", "declare const client: { web(): void };\n"),
            ("api/global.d.ts", "export {};\ndeclare global { const client: { api(): void }; }\n"),
            ("web/main.ts", "client.web();\n"), ("api/main.ts", "client.api();\n"),
            ("other.ts", "client.web();\n"),
        ]);
        for dir in order {
            let line = if dir == "web" { 1 } else { 2 };
            let file = format!("{dir}/main.ts");
            let place = format!("{dir}/global.d.ts:{line}");
            assert_eq!(p.definition(&file, "‸client."), [format!("{place} client")]);
            assert_eq!(p.definition(&file, &format!("client.‸{dir}")), [format!("{place} {dir}")]);
        }
        for dir in order {
            let file = format!("{dir}/main.ts");
            assert_eq!(p.references(&file, "‸client."), [format!("{file}:1 client")]);
            assert_eq!(p.references(&file, &format!("client.‸{dir}")), [format!("{file}:1 {dir}")]);
        }
        assert!(p.definition("other.ts", "‸client.").is_empty());
    }
}

#[test]
fn a_reference_query_does_not_add_globals() {
    let mut p = Project::new(&[
        ("one/tsconfig.json", "{}"), ("two/tsconfig.json", "{}"),
        ("one/main.ts", "export const shared = 1;\nclient();\n"),
        ("two/other.ts", "import { shared } from '../one/main';\ndeclare global { function client(): void }\nshared;\n"),
    ]);
    assert!(p.definition("one/main.ts", "‸client()").is_empty());
    assert_eq!(p.references("one/main.ts", "const ‸shared"), ["two/other.ts:1 shared", "two/other.ts:3 shared"]);
    assert!(p.definition("one/main.ts", "‸client()").is_empty());
    let missing = p.at(None, "one/main.ts", "‸client()", Action::References);
    assert!(missing.definitions.is_empty() && missing.references.is_empty(), "{missing:?}");
}

#[test]
fn global_augmentations_in_source_are_scoped_too() {
    let mut p = Project::new(&[
        ("one/tsconfig.json", "{}"), ("two/tsconfig.json", "{}"),
        ("one/client.ts", "export {};\ndeclare global { const client: { one(): void }; }\n"),
        ("one/main.ts", "client.one();\n"),
        ("two/client.ts", "export {};\ndeclare global { const client: { two(): void }; }\n"),
        ("two/main.ts", "client.two();\n"),
    ]);
    for dir in ["one", "two"] {
        let file = format!("{dir}/main.ts");
        let definition = format!("{dir}/client.ts:2 client");
        assert_eq!(p.definition(&file, "‸client."), std::slice::from_ref(&definition));
        let all = p.at(None, &file, "‸client.", Action::References);
        assert_eq!(places(&all.definitions), [definition]);
        assert_eq!(places(&all.references), [format!("{file}:1 client")]);
    }
}

#[test]
fn only_workspace_members_supply_built_modules() {
    for (config, text) in [
        ("package.json", r#"{"workspaces":{"packages":["libs/*","!libs/skip"]}}"#),
        ("pnpm-workspace.yaml", "packages:\n  - 'libs/*'\n  - '!libs/skip'\n"),
        ("pnpm-workspace.yaml", "packages: ['libs/*', '!libs/skip']\n"),
        ("pnpm-workspace.yaml", "packages:\n- 'libs/*'\n\n# Disabled\n- '!libs/skip'\n"),
        ("package.json", "{}"),
    ] {
        let mut p = Project::new(&[
            (config, text),
            ("libs/core/package.json", r#"{"name":"core","exports":{"./ok":"./dist/ok.js","./blocked":null}}"#),
            ("libs/core/src/ok.ts", "export const ok = 1;"),
            ("libs/core/src/blocked.ts", "export const blocked = 1;"),
            ("libs/core/src/private.ts", "export const hidden = 1;"),
            ("libs/skip/package.json", r#"{"name":"skip"}"#), ("libs/skip/src/index.ts", "export const skip = 1;"),
            ("fixtures/f/package.json", r#"{"name":"f"}"#), ("fixtures/f/src/index.ts", "export const fixture = 1;"),
            ("archive/old/package.json", r#"{"name":"old"}"#), ("archive/old/src/index.ts", "export const old = 1;"),
            ("main.ts", "import { ok } from 'core/ok';\nimport { blocked } from 'core/blocked';\nimport { hidden } from 'core/private';\nimport { fixture } from 'f';\nimport { skip } from 'skip';\nimport { old } from 'old';\nok; blocked; hidden; fixture; skip; old;\n"),
        ]);
        assert_eq!(p.definition("main.ts", "‸ok;"), ["libs/core/src/ok.ts:1 ok"]);
        for name in ["blocked", "hidden", "fixture", "skip", "old"] {
            if name == "skip" && text == "{}" { continue; }
            assert!(p.definition("main.ts", &format!("‸{name};")).is_empty(), "{config}: {name}");
        }
    }
}

#[test]
fn repeated_references_pick_up_new_uses_and_changes_in_other_files() {
    let mut p = Project::new(&[("a.ts", "export function run() {}\n"), ("b.ts", "import { run } from './a';\nrun();\n")]);
    let first = commit_all(&p.root, "first", 1_700_000_000);
    let at = |p: &mut Project, rev| places(&p.at(rev, "a.ts", "function ‸run", Action::References).references);
    let old = ["b.ts:1 run", "b.ts:2 run"];
    assert_eq!(at(&mut p, Some(&first)), old);
    assert_eq!(at(&mut p, Some(&first)), old);
    assert_eq!(at(&mut p, None), old);
    write(&p.root, "b.ts", b"import { run } from './a';\n\nrun();\n");
    assert_eq!(at(&mut p, None), ["b.ts:1 run", "b.ts:3 run"]);
    write(&p.root, "c.ts", b"import { run } from './a';\nrun();\n");
    assert_eq!(at(&mut p, None).len(), 4);
    assert_eq!(at(&mut p, Some(&first)), old);
}

/// Whether a file declares anything for all others is in what it says, not in its name.
#[test]
fn globals_that_a_file_comes_to_declare_are_found() {
    let mut p = Project::new(&[("tsconfig.json", "{}"), ("augment.ts", "export {};\n"), ("caller.ts", "client();\n")]);
    assert!(p.definition("caller.ts", "‸client();").is_empty());
    write(&p.root, "augment.ts", b"export {};\ndeclare global { function client(): void }\n");
    assert_eq!(p.definition("caller.ts", "‸client();"), ["augment.ts:2 client"]);
    write(&p.root, "augment.ts", b"export {};\n");
    assert!(p.definition("caller.ts", "‸client();").is_empty());
}

#[test]
fn globals_that_a_file_declares_in_another_commit_are_found() {
    let mut p = Project::new(&[("tsconfig.json", "{}"), ("caller.ts", "client();\n"), ("augment.ts", "export {};\n")]);
    let first = commit_all(&p.root, "first", 1_700_000_000);
    write(&p.root, "augment.ts", b"export {};\ndeclare global { function client(): void }\n");
    let second = commit_all(&p.root, "second", 1_700_000_050);
    let mut look = |rev: &str| {
        let what = Preparation { root: p.root.clone(), rev: Some(rev.to_owned()), paths: vec!["caller.ts".into()] };
        for part in 0..10 {
            if !p.provider.prepare(&what, part).unwrap() {
                break;
            }
        }
        places(&p.at(Some(rev), "caller.ts", "‸client();", Action::Definition).definitions)
    };
    assert!(look(&first).is_empty());
    assert_eq!(look(&second), ["augment.ts:2 client"]);
    assert!(look(&first).is_empty());
}
