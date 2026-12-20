// Between the language service and the app. Only this file and the pinned compiler are ever run;
// the repository is data, read through `host(what, path)` when the compiler asks for it:
//
//   read, stamp    a file's text, and what changes with it
//   file, dir      whether it is there; dirs: the folders in one; real: without links
//   find           the sources with any of the given words in them
//
// The repository's own files are the ones of the version shown, at /repo. What is installed in its
// node_modules and isn't in that version is read from disk, for types only.
"use strict";

const ROOT = "/repo/";
const SOURCE = /\.[cm]?[jt]sx?$/;
const EXTENSIONS = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"];
/** Lines longer than this aren't shown as results. */
const LONG_LINE = 65536;

let libraries;
/** The files of the version shown, and what each folder has. */
let paths = new Set(), folders = new Map();
/** By the tsconfig.json or jsconfig.json that says how they are compiled; and of each file. */
let projects = new Map(), projectOf = new Map();
/** The repository's packages by name. */
let packages;
/** Services whose files another one is about to take over. */
let retired = [];

const dir = path => path.slice(0, path.lastIndexOf("/")) || "/";
const base = path => path.slice(path.lastIndexOf("/") + 1);
const trim = path => path.length > 1 && path.endsWith("/") ? path.slice(0, -1) : path;
const installed = path => /^\/repo\/(.*\/)?node_modules(\/|$)/.test(path);
const disk = (what, path) => host(what, trim(path).slice(ROOT.length));
const read = (what, p) => paths.has(p) ? disk(what, p) : installed(p) ? disk(what + "Installed", p) : undefined;

const fs = {
  fileExists: p => paths.has(p) || libraries.has(p) || (installed(p) && disk("file", p) !== undefined),
  readFile: p => libraries.get(p) ?? read("read", p),
  directoryExists: p => folders.has(trim(p)) || trim(p) === "/lib" || (installed(p) && disk("dir", p) !== undefined),
  getDirectories(p) {
    const here = folders.get(trim(p))?.directories ?? [];
    return installed(p) ? [...new Set([...here, ...JSON.parse(disk("dirs", p) ?? "[]")])] : here;
  },
  realpath: p => installed(p) && !paths.has(p) && !folders.has(trim(p)) ? ROOT + (disk("real", p) ?? p.slice(ROOT.length)) : p,
  getCurrentDirectory: () => "/repo",
};

function dvLibraries(json) {
  libraries = new Map(Object.entries(JSON.parse(json)).map(([name, text]) => ["/lib/" + name, text]));
  return "";
}

/** Another set of files, or other settings in them. */
function dvTree(json) {
  paths = new Set(JSON.parse(json).map(p => ROOT + p));
  folders = new Map();
  const folder = path => {
    let f = folders.get(path);
    if (!f) {
      folders.set(path, f = { files: [], directories: [] });
      if (path !== "/") folder(dir(path)).directories.push(base(path));
    }
    return f;
  };
  for (const p of paths) folder(dir(p)).files.push(base(p));
  for (const own of projects.values()) retire(own);
  projects = new Map();
  projectOf = new Map();
  packages = undefined;
  return "";
}

// ---- projects --------------------------------------------------------------------------------

function project(file) {
  if (projects.has(file)) return projects.get(file);
  const read = file && ts.readConfigFile(file, fs.readFile);
  const parsed = file && ts.parseJsonConfigFileContent(read.config ?? {}, {
    ...fs,
    useCaseSensitiveFileNames: true,
    readDirectory: (p, extensions, exclude, include, depth) =>
      ts.matchFiles(p, extensions, exclude, include, true, "/repo", depth, f => folders.get(trim(f)) ?? { files: [], directories: [] }, f => f),
  }, dir(file), undefined, file);
  const options = parsed?.options ?? {
    module: ts.ModuleKind.Preserve, moduleResolution: ts.ModuleResolutionKind.Bundler,
    jsx: ts.JsxEmit.Preserve, target: ts.ScriptTarget.ESNext,
  };
  const found = {
    file, options,
    files: new Set(parsed?.fileNames),
    references: (parsed?.projectReferences ?? []).map(ts.resolveProjectReferencePath).filter(p => paths.has(p)),
    /** Declarations that nothing has to import. */
    ambient: (parsed?.fileNames ?? []).filter(p => /\.d\.[cm]?ts$/.test(p) && paths.has(p)),
    modules: ts.createModuleResolutionCache("/repo", p => p, options),
    resolved: new Map(),
    /** One program reads every project: each import is resolved as its own one says, and what is
        left is how the project looked at checks. */
    settings: {
      ...options, configFilePath: file ?? "/repo/tsconfig.json",
      // Every file has a scope of its own, and the installed @types count as they did before 6.0.
      moduleDetection: ts.ModuleDetectionKind.Force, types: [...options.types ?? [], "*"],
      allowJs: true, checkJs: undefined, maxNodeModuleJsDepth: 0, skipLibCheck: true,
      noEmit: true, composite: undefined, incremental: undefined, declaration: undefined, plugins: undefined,
    },
  };
  projects.set(file, found);
  return found;
}

/** `config`, or the project it refers to, that has `path`. */
function having(config, path, seen = new Set()) {
  if (seen.has(config.file)) return;
  seen.add(config.file);
  if (config.files.has(path)) return config;
  for (const file of config.references) {
    const found = having(project(file), path, seen);
    if (found) return found;
  }
}

/** The project `path` is in, else the nearest one. */
function projectFor(path) {
  let found = projectOf.get(path), nearest;
  for (let at = dir(path); !found && at !== "/"; at = dir(at)) {
    const file = ["tsconfig.json", "jsconfig.json"].map(name => at + "/" + name).find(p => paths.has(p));
    if (!file) continue;
    nearest ??= project(file);
    found = having(project(file), path);
  }
  found ??= nearest ?? project(undefined);
  projectOf.set(path, found);
  return found;
}

// ---- modules ---------------------------------------------------------------------------------

function resolve(literal, from, source) {
  const { resolved, options, modules } = projectFor(from);
  const name = literal.text, mode = ts.getModeForUsageLocation(source, literal, options);
  const key = [dir(from), name, mode].join("\0");
  if (!resolved.has(key)) {
    const found = ts.resolveModuleName(name, from, options, fs, modules, undefined, mode).resolvedModule;
    const at = found?.resolvedFileName;
    // What is built from the repository's own packages isn't in the version shown.
    const source = at && (paths.has(at) || installed(at)) ? undefined : sourceOf(name);
    resolved.set(key, source
      ? { resolvedFileName: source, extension: ts.extensionFromPath(source), isExternalLibraryImport: false }
      : at && (paths.has(at) || installed(at)) ? found : undefined);
  }
  return resolved.get(key);
}

/** The root package and the directories listed by its package manager. */
function workspace() {
  let list;
  try { list = JSON.parse(fs.readFile(ROOT + "package.json")).workspaces; } catch { }
  if (!Array.isArray(list)) list = list?.packages;
  const yaml = fs.readFile(ROOT + "pnpm-workspace.yaml")?.split(/\r?\n/);
  const start = yaml?.findIndex(line => /^packages:/.test(line));
  if (start >= 0) {
    const inline = yaml[start].slice("packages:".length).match(/\[([^\]]*)\]/);
    list = inline ? inline[1].split(",") : [];
    for (const line of yaml.slice(start + 1)) {
      if (/^\s*(#|$)/.test(line)) continue;
      const item = line.match(/^\s*-\s+(.+)/);
      if (!item) break;
      list.push(item[1].replace(/\s+#.*$/, ""));
    }
    list = list.map(p => p.trim().replace(/^(['"])(.*)\1$/, "$2")).filter(Boolean);
  }
  // Without a manifest, only try the usual top-level package layouts.
  if (!Array.isArray(list)) return p => /^(packages|libs)\/[^/]+$/.test(p);
  const patterns = list.filter(p => typeof p === "string").map(p => {
    const glob = p.replace(/^!?(?:\.\/)?/, "").replace(/\/$/, "").replace(/[.+^${}()|[\]\\]/g, "\\$&")
      .replace(/\*\*\/|\*\*|\*|\?/g, w => ({ "**/": "(?:.*/)?", "**": ".*", "*": "[^/]*", "?": "[^/]" })[w]);
    return { exclude: p.startsWith("!"), match: new RegExp("^" + glob + "$") };
  });
  return p => patterns.some(g => !g.exclude && g.match.test(p)) && !patterns.some(g => g.exclude && g.match.test(p));
}

/** The source of a module of one of the repository's packages. */
function sourceOf(module) {
  if (/^[./#]/.test(module)) return;
  if (!packages) {
    packages = new Map();
    const member = workspace();
    for (const p of paths) {
      if (base(p) !== "package.json") continue;
      if (p !== ROOT + "package.json" && !member(dir(p).slice(ROOT.length))) continue;
      let json;
      try { json = JSON.parse(fs.readFile(p)); } catch { continue; }
      // Of several with the same name (fixtures), none.
      if (typeof json?.name === "string") packages.set(json.name, packages.has(json.name) ? undefined : { at: dir(p), json });
    }
  }
  const name = module.split("/", module[0] === "@" ? 2 : 1).join("/");
  const found = packages.get(name);
  if (!found) return;
  const { at, json } = found, sub = "." + module.slice(name.length), targets = [];
  const collect = value => {
    if (typeof value === "string") targets.push(value);
    else if (value && typeof value === "object") Object.values(value).forEach(collect);
  };
  const exported = json.exports, perPath = exported && typeof exported === "object" && Object.keys(exported).some(k => k[0] === ".");
  if (perPath && !Object.hasOwn(exported, sub)) {
    const patterns = Object.keys(exported).filter(k => k.includes("*"));
    patterns.sort((a, b) => b.indexOf("*") - a.indexOf("*") || b.length - a.length);
    for (const pattern of patterns) {
      const [before, after] = pattern.split("*");
      if (!sub.startsWith(before) || !sub.endsWith(after)) continue;
      collect(exported[pattern]);
      const part = sub.slice(before.length, sub.length - after.length);
      for (let i = 0; i < targets.length; i++) targets[i] = targets[i].replaceAll("*", part);
      break;
    }
  } else if (perPath) collect(exported[sub]);
  else if (sub === ".") collect(exported);
  if (exported !== undefined && !targets.length) return;
  if (sub === "." && exported === undefined) [json.source, json.types, json.typings, json.module, json.main].forEach(collect);
  for (const target of targets) {
    const path = at + "/" + target.replace(/^\.\//, "");
    if (paths.has(path)) return SOURCE.test(path) ? path : undefined;
  }
  const places = targets.flatMap(target => {
    const file = target.replace(/^\.?\//, "").replace(/(\.d)?\.[cm]?[jt]sx?$/, "");
    const inner = file.slice(file.indexOf("/") + 1);
    return [file, "src/" + inner, inner, "src/" + file];
  });
  places.push(...sub === "." ? ["src/index", "index", "src/main"] : ["src" + sub.slice(1), sub.slice(2)]);
  for (const place of places) {
    for (const file of [place, place + "/index"]) {
      const extension = EXTENSIONS.find(x => paths.has(`${at}/${file}${x}`));
      if (extension) return `${at}/${file}${extension}`;
    }
  }
}

// ---- programs --------------------------------------------------------------------------------

// Putting a program together is what takes long, so it is kept while its files are the same. A
// project has one for definitions and another for references: those need every file that may use a
// name, and would undo the other's.

/** Every request checks the disk once. While answering it, repeated language service calls see the
    same program until more source files are added. */
let projectVersion = 0;
/** Programs put together so far. */
let built = 0;
/** The one that answers now. */
let current;
/** Projects with programs, the last one asked about at the end. */
const recent = [];
const MOST_PROJECTS = 3;

const registry = ts.createDocumentRegistry(true, "/repo");
const versionOf = p => libraries.has(p) ? "1" : read("stamp", p) ?? "";
/** Texts handed to the compiler, so that one is not read again for every program. */
const snapshots = new Map();
const MOST_TEXT = 64 << 20;
let textKept = 0;

function snapshot(p) {
  const version = versionOf(p), known = snapshots.get(p);
  if (known?.version === version) return known.text;
  const read = fs.readFile(p);
  if (read === undefined) return;
  const text = ts.ScriptSnapshot.fromString(read);
  if (known) textKept -= known.text.getLength();
  if (textKept + read.length > MOST_TEXT) {
    snapshots.clear();
    textKept = 0;
  }
  textKept += read.length;
  snapshots.set(p, { version, text });
  return text;
}

/** The declarations of `own` that nothing has to import. */
function ambient(own) {
  const roots = own.ambient.slice();
  // A module can augment the global scope without being imported or named .d.ts.
  if (own.file) {
    for (const p of candidates(["global"], own)) {
      if (own.files.has(p) && !roots.includes(p) && /\bdeclare\s+global\s*\{/.test(fs.readFile(p))) roots.push(p);
    }
  }
  return roots;
}

/** Has `own` answer from here on: where names are defined, or all their `uses`. */
function open(own, uses) {
  own.programs ??= {};
  current = own.programs[uses ? "uses" : "definitions"] ??= serve(own);
  const at = recent.indexOf(own);
  if (at >= 0) recent.splice(at, 1);
  recent.push(own);
  if (recent.length > MOST_PROJECTS) retire(recent[0]);
}

function serve(own) {
  const made = { roots: ambient(own), program: undefined, answers: new Map() };
  made.service = ts.createLanguageService({
    getProjectVersion: () => String(projectVersion),
    ...fs,
    useCaseSensitiveFileNames: () => true,
    getCompilationSettings: () => own.settings,
    getDefaultLibFileName: options => "/lib/" + ts.getDefaultLibFileName(options),
    getScriptFileNames: () => made.roots,
    getScriptVersion: versionOf,
    getScriptSnapshot: snapshot,
    resolveModuleNameLiterals: (names, from, _redirect, _options, source) => names.map(name => ({ resolvedModule: resolve(name, from, source) })),
  }, registry);
  return made;
}

/** Forgets the programs of `own`. Their files go once the next program has taken those it needs. */
function retire(own) {
  retired.push(...Object.values(own.programs ?? {}));
  own.programs = undefined;
  const at = recent.indexOf(own);
  if (at >= 0) recent.splice(at, 1);
}

/** The program, with `files` in it. */
function program(files = []) {
  const get = () => {
    const now = current.service.getProgram();
    if (now !== current.program) {
      built++;
      current.program = now;
      current.answers.clear();
      retired.splice(0).forEach(old => old.service.dispose());
    }
    return now;
  };
  let now = current.roots.length && (current.program || !files.length) ? get() : undefined;
  const missing = files.filter(p => !now?.getSourceFile(p));
  if (missing.length) {
    current.roots = [...new Set([...current.roots, ...missing])];
    projectVersion++;
    now = get();
  }
  return now;
}

function dvBuilt() {
  return String(built);
}

/** Does one part of reading the projects of some files before anything is asked about them: first
    for definitions, the first file's project before the others, then for the uses of its names. */
function dvPrepare(json) {
  projectVersion++;
  const [wanted, part] = JSON.parse(json), of = new Map();
  for (const p of wanted.map(p => ROOT + p)) {
    if (!paths.has(p) || !SOURCE.test(p)) continue;
    const own = projectFor(p);
    if (of.has(own)) of.get(own).push(p); else of.set(own, [p]);
  }
  const [first, ...others] = of;
  if (!first) return "";
  others.sort((a, b) => b[1].length - a[1].length).splice(MOST_PROJECTS - 1);
  const parts = [first, ...others].map(([own, files]) => () => prepared(own, false, files));
  // Those its configuration leaves out too, such as tests: they use names as well.
  const all = [...paths].filter(p => SOURCE.test(p) && projectFor(p) === first[0] && isCandidate(p, first[0]));
  if (all.length <= MOST_PREPARED) {
    for (let to = AT_ONCE; to - AT_ONCE < all.length; to += AT_ONCE) parts.push(() => prepared(first[0], true, all.slice(0, to)));
  }
  parts[part]?.();
  return part + 1 < parts.length ? "more" : "";
}

function prepared(own, uses, files) {
  open(own, uses);
  program(files)?.getTypeChecker();
}

/** Files of one project read ahead, and how many at once: a lookup waits for those. */
const MOST_PREPARED = 3000, AT_ONCE = 500;

// ---- lookups ---------------------------------------------------------------------------------

// JavaScriptCore has no TextEncoder. The compiler counts in UTF-16, the app in UTF-8.
function bytes(text) {
  let count = 0;
  for (const ch of text) {
    const n = ch.codePointAt(0);
    count += n <= 0x7f ? 1 : n <= 0x7ff ? 2 : n <= 0xffff ? 3 : 4;
  }
  return count;
}

const tokenAt = (source, at) => ts.getTouchingPropertyName(source, at);

/** Whether `node` is something to look up: a name, or the module of an import. */
function isName(node) {
  if (ts.isIdentifier(node) || ts.isPrivateIdentifier(node)) return true;
  if ([ts.SyntaxKind.ThisKeyword, ts.SyntaxKind.SuperKeyword, ts.SyntaxKind.ConstructorKeyword].includes(node.kind)) return true;
  if (!ts.isStringLiteralLike(node)) return false;
  const { parent } = node;
  return isModule(node) || ts.isElementAccessExpression(parent) && parent.argumentExpression === node || parent.name === node;
}

const isModule = node => ts.isStringLiteralLike(node) && (node.parent.moduleSpecifier === node || ts.isExternalModuleReference(node.parent)
  || ts.isCallExpression(node.parent) && ts.isLiteralTypeNode(node.parent) === false && (node.parent.expression.kind === ts.SyntaxKind.ImportKeyword || node.parent.expression.getText() === "require")
  || ts.isLiteralTypeNode(node.parent) && ts.isImportTypeNode(node.parent.parent));

/** What a file that isn't the repository's belongs to. */
function owner(file) {
  if (!installed(file)) return base(file);
  const [first, second] = file.slice(file.lastIndexOf("/node_modules/") + 14).split("/");
  if (first !== "@types") return first[0] === "@" ? first + "/" + second : first;
  return second.includes("__") ? "@" + second.replace("__", "/") : second;
}

/** Collects places, each once, up to the limit. */
function collector(now, limit) {
  const seen = new Set(), starts = new Map(), all = { more: false };
  let size = 0;
  const lines = source => {
    let at = starts.get(source);
    if (!at) {
      // As git counts them: the compiler also ends lines at U+2028 and at a lone CR.
      at = [0];
      for (let i = source.text.indexOf("\n"); i >= 0; i = source.text.indexOf("\n", i + 1)) at.push(i + 1);
      starts.set(source, at);
    }
    return at;
  };
  all.lines = lines;
  all.add = (list, { fileName, textSpan }) => {
    const key = fileName + "\0" + textSpan.start;
    if (seen.has(key)) return;
    seen.add(key);
    const source = now.getSourceFile(fileName);
    if (!source) return;
    const at = lines(source);
    let from = 0, to = at.length;
    while (to - from > 1) {
      const middle = (from + to) >> 1;
      if (at[middle] <= textSpan.start) from = middle; else to = middle;
    }
    const line = source.text.slice(at[from], at[from + 1] === undefined ? undefined : at[from + 1] - 1).replace(/\r$/, "");
    const column = textSpan.start - at[from];
    size += line.length;
    if (line.length > LONG_LINE || list.length >= limit || size > 4000000) {
      all.more = true;
      return;
    }
    list.push({
      path: fileName.slice(ROOT.length), line: from + 1,
      start: bytes(line.slice(0, column)), end: bytes(line.slice(0, column + textSpan.length)), text: line,
    });
  };
  return all;
}

/** The search for an answer brought files in that the first one didn't cover. */
let expanded;

function dvQuery(json) {
  projectVersion++;
  const q = JSON.parse(json), path = ROOT + q.path, own = projectFor(path);
  open(own, q.references);
  if (!q.references) return lookup(q, path, own, program([path]));
  // Include candidates before the first type check. They stay: the next name may be in them too.
  const now = program([path, ...candidates([q.symbol], own)]);
  // The compiler has found the very same program, and the candidates cover the entire search.
  const known = current.answers.get(json);
  if (known) return known;
  expanded = false;
  const answer = lookup(q, path, own, now);
  if (!expanded) current.answers.set(json, answer);
  return answer;
}

function candidates(words, own) {
  return JSON.parse(host("find", JSON.stringify(words)) ?? "[]").map(p => ROOT + p).filter(p => isCandidate(p, own));
}

/** Declarations count in their own project only. */
const isCandidate = (path, own) => !/\.d\.[cm]?ts$/.test(path) || own.files.has(path);

function declaredGlobally(now, path, at) {
  const source = now.getSourceFile(path);
  return source.isDeclarationFile && !ts.isExternalModule(source)
    || ts.findAncestor(tokenAt(source, at), n => ts.isModuleDeclaration(n) && !!(n.flags & ts.NodeFlags.GlobalAugmentation));
}

function lookup(q, path, own, now) {
  const answer = { definitions: [], references: [], note: undefined, more: false };
  const source = now.getSourceFile(path);
  if (!source) return JSON.stringify({ ...answer, note: "Not a readable source" });
  const places = collector(now, q.limit);
  const at = places.lines(source)[q.line - 1] + q.column, token = tokenAt(source, at);
  const said = token?.getText(source);
  if (!token || token.getStart(source) > at || !isName(token) || (ts.isStringLiteralLike(token) ? !said.includes(q.symbol) : said.replace(/^#/, "") !== q.symbol.replace(/^#/, "")))
    return JSON.stringify({ ...answer, note: "Not a name" });

  let missing, outside, foreign = false;
  const global = new Set();
  const starts = [{ path, at }];
  for (const d of current.service.getDefinitionAtPosition(path, at) ?? []) {
    if (d.failedAliasResolution) missing = importedFrom(now, d) ?? missing;
    else if (paths.has(d.fileName)) {
      if (declaredGlobally(now, d.fileName, d.textSpan.start)) {
        if (d.fileName !== path && !own.files.has(d.fileName)) {
          foreign = true;
          continue;
        }
        global.add(d.fileName);
      }
      places.add(answer.definitions, d);
      if (d.fileName !== path || d.textSpan.start !== at) starts.push({ path: d.fileName, at: d.textSpan.start });
    } else if (fs.fileExists(d.fileName)) outside = owner(d.fileName);
  }
  if (isModule(token)) missing ??= token.text;
  if (!answer.definitions.length)
    answer.note = outside ? `Defined in ${outside}` : missing ? `Can't find ${missing}` : "No definition found";
  answer.more = places.more;
  if (!q.references || isModule(token) || foreign && !answer.definitions.length) return JSON.stringify(answer);

  // From where it is defined as well: an import has a name, and uses, of its own.
  const counts = p => paths.has(p) && (!global.size || [...global].every(file => projectFor(p).files.has(file) || file === p));
  const groups = referencesOf(q.symbol, starts, own, counts);
  now = program();
  const found = collector(now, q.limit), definitions = [];
  for (const g of groups) for (const d of [g.definition, ...g.references]) if (counts(d.fileName) && isDefinitionOf(now, g, d)) found.add(definitions, d);
  for (const g of groups) for (const r of g.references) if (counts(r.fileName)) found.add(answer.references, r);
  if (definitions.length) answer.definitions = definitions;
  // The compiler's order is that in which files were read.
  answer.references.sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : a.line - b.line || a.start - b.start);
  answer.more ||= found.more;
  return JSON.stringify(answer);
}

/** Whether `place` defines what `group` is about, be it one of several times. An import doesn't. */
function isDefinitionOf(now, group, place) {
  if (group.imported || group.definition.kind === ts.ScriptElementKind.alias) return false;
  if (place === group.definition) return true;
  const { fileName, textSpan } = group.definition, defined = now.getSourceFile(fileName);
  const node = tokenAt(now.getSourceFile(place.fileName), place.textSpan.start);
  if (!defined || node.parent?.name !== node || ts.isPropertyAccessExpression(node.parent)) return false;
  const checker = now.getTypeChecker(), symbol = checker.getSymbolAtLocation(node);
  return !!symbol && symbol === checker.getSymbolAtLocation(tokenAt(defined, textSpan.start));
}

/** The module that the import `d` is of. */
function importedFrom(now, d) {
  const node = tokenAt(now.getSourceFile(d.fileName), d.textSpan.start);
  const statement = ts.findAncestor(node, n => n.moduleSpecifier || ts.isImportEqualsDeclaration(n));
  return (statement?.moduleSpecifier ?? statement?.moduleReference?.expression)?.text;
}

/** Every use of what is at each of `starts`. The program only has what its files import, so the
    ones that may use it are added: those that say its name, or another that it is exported by. */
function referencesOf(name, starts, own, counts) {
  const asked = new Set([name]), started = new Set(), groups = [];
  let next = starts, shared = false;
  for (;;) {
    for (const s of next) started.add(s.path + "\0" + s.at);
    const look = list => list.flatMap(s => (current.service.findReferences(s.path, s.at) ?? []).map(g => ({ ...g, imported: s.imported })));
    groups.push(...look(next));
    shared ||= next.some(s => isShared(s.path, s.at, groups));
    while (shared) {
      const now = program();
      const words = [...new Set([name, ...groups.flatMap(g => namesOf(now, g))])].filter(w => !asked.has(w));
      if (!words.length) break;
      words.forEach(w => asked.add(w));
      expanded = true;
      program(candidates(words, own).filter(counts));
      groups.splice(0, groups.length, ...look(starts));
    }
    const now = program();
    next = groups.flatMap(g => g.references.flatMap(r => importedAs(now, r) ?? [])).filter(s => !started.has(s.path + "\0" + s.at));
    if (!next.length) return groups;
    starts = [...starts, ...next];
  }
}

/** Of a name taken from `await import(…)`: the variable it is in from there on. */
function importedAs(now, { fileName, textSpan }) {
  const source = paths.has(fileName) && now.getSourceFile(fileName);
  const { parent } = source ? tokenAt(source, textSpan.start) : {};
  if (!parent || !ts.isBindingElement(parent) || !ts.isIdentifier(parent.name) || (parent.propertyName ?? parent.name).getStart(source) !== textSpan.start) return;
  const { initializer } = parent.parent.parent;
  const call = initializer && ts.isAwaitExpression(initializer) ? initializer.expression : initializer;
  if (call && ts.isCallExpression(call) && call.expression.kind === ts.SyntaxKind.ImportKeyword) return { path: fileName, at: parent.name.getStart(source), imported: true };
}

/** Whether anything outside the file can use what is at `at`. */
function isShared(path, at, groups) {
  const now = program(), checker = now.getTypeChecker();
  const symbol = checker.getSymbolAtLocation(tokenAt(now.getSourceFile(path), at));
  if (!symbol || symbol.parent || symbol.exportSymbol || symbol.flags & ts.SymbolFlags.Alias) return true;
  const global = d => d.getSourceFile().isDeclarationFile || d.getSourceFile().fileName !== path || ts.findAncestor(d, ts.isModuleDeclaration)
    // `{ name }` names a property too.
    || ts.isBindingElement(d) && ts.isObjectBindingPattern(d.parent) && !d.propertyName;
  if (!symbol.declarations || symbol.declarations.some(global)) return true;
  return groups.some(g => g.references.some(r => {
    const { parent } = tokenAt(now.getSourceFile(r.fileName), r.textSpan.start);
    return ts.isExportSpecifier(parent) || ts.isExportAssignment(parent) || ts.isShorthandPropertyAssignment(parent) || isCommonJsExport(parent);
  }));
}

const isCommonJsExport = node => ts.isBinaryExpression(node) && /^(module\.)?exports\b/.test(node.left.getText());

/** The names that files which use the symbol of `group` can have for it. */
function namesOf(now, group) {
  const names = [];
  const isWord = text => /^[\p{ID_Start}$_#][\p{ID_Continue}$\u200c\u200d]*$/u.test(text);
  for (const { fileName, textSpan } of [group.definition, ...group.references]) {
    const source = paths.has(fileName) && now.getSourceFile(fileName);
    if (!source) continue;
    const node = tokenAt(source, textSpan.start), { parent } = node;
    if (!parent) continue;
    if (isWord(node.getText(source)) && fileName === group.definition.fileName && textSpan.start === group.definition.textSpan.start) names.push(node.getText(source));
    const asDefault = ts.isExportSpecifier(parent) ? parent.name.text === "default"
      : ts.isExportAssignment(parent) || isCommonJsExport(parent)
        || parent.name === node && !!(ts.canHaveModifiers(parent) && ts.getModifiers(parent)?.some(m => m.kind === ts.SyntaxKind.DefaultKeyword));
    if (asDefault) names.push(...moduleNames(fileName));
    else if (ts.isExportSpecifier(parent)) names.push(parent.name.text);
  }
  return names;
}

/** What imports of `file` have in them. */
function moduleNames(file) {
  const stem = base(file).replace(SOURCE, "").replace(/\.d$/, "");
  const names = stem === "index" ? [base(dir(file)), ...[".", "./", "..", "../"].flatMap(p => [`"${p}"`, `'${p}'`])] : [stem];
  for (let at = dir(file); at !== "/"; at = dir(at)) {
    if (!paths.has(at + "/package.json")) continue;
    let name;
    try { ({ name } = JSON.parse(fs.readFile(at + "/package.json"))); } catch { }
    if (typeof name === "string" && sourceOf(name) === file) names.push(name);
    break;
  }
  return names;
}
