use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use pirap_application::ports::{LoadedPackage, LoadedPackages};
use pirap_domain::PackageDependencies;
use rquickjs::context::EvalOptions;
use rquickjs::function::This;
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{Ctx, Error, Exception, Function, Module, Object, Persistent, Result, Value};
use serde_json::Value as Json;

use crate::engine::State;

const DESCRIPTION: &str = "package.json";
const ENTRY: &str = "pirap:package:";
const ENDINGS: [&str; 5] = ["", ".js", ".json", ".cjs", ".mjs"];
const IN_A_FOLDER: [&str; 4] = ["index.js", "index.json", "index.cjs", "index.mjs"];
const MOST_BYTES_OF_A_PATH: usize = 4 * 1024;
const NOT_FOUND: &str = "MODULE_NOT_FOUND";
const PARTS_OF_NODE: &str = " assert async_hooks buffer child_process cluster console constants \
    crypto dgram diagnostics_channel dns domain events fs http http2 https inspector module net \
    os path perf_hooks process punycode querystring readline repl stream string_decoder sys \
    timers tls trace_events tty url util v8 vm wasi worker_threads zlib ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    Import,
    Require,
}

impl How {
    fn accepts(self, condition: &str) -> bool {
        match condition {
            "browser" | "default" => true,
            "import" => self == Self::Import,
            "require" => self == Self::Require,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    CommonJs,
    Module,
    Json,
}

struct Shelved {
    files: BTreeMap<String, Vec<u8>>,
    dependencies: PackageDependencies,
    about: Json,
}

impl Shelved {
    fn new(package: LoadedPackage) -> Self {
        let files = package.files.0;
        Self {
            about: described(&files, DESCRIPTION),
            files,
            dependencies: package.dependencies,
        }
    }

    fn file(&self, path: &str) -> Option<String> {
        let ending = ENDINGS.into_iter().map(|ending| format!("{path}{ending}"));
        ending
            .into_iter()
            .find(|path| self.files.contains_key(path))
    }

    fn file_or_folder(&self, path: &str) -> Option<String> {
        self.file(path).or_else(|| self.main_of(path))
    }

    fn main_of(&self, folder: &str) -> Option<String> {
        let about = described(&self.files, &inside(folder, DESCRIPTION));
        let index = |folder: &str| {
            let mut all = IN_A_FOLDER.into_iter().map(|file| inside(folder, file));
            all.find(|path| self.files.contains_key(path))
        };
        let main = about["main"].as_str().and_then(|main| joined(folder, main));
        main.and_then(|main| self.file(&main).or_else(|| index(&main)))
            .or_else(|| index(folder))
    }

    fn offered(&self, part: &str, how: How) -> Option<String> {
        match &self.about["exports"] {
            Json::Null if part.is_empty() => self.main_of(""),
            Json::Null => self.file_or_folder(&joined("", part)?),
            exports => {
                let wanted = if part.is_empty() {
                    ".".to_owned()
                } else {
                    format!("./{part}")
                };
                let path = joined("", &chosen(exports, &wanted, how)?)?;
                self.files.contains_key(&path).then_some(path)
            }
        }
    }

    fn kind(&self, path: &str) -> Option<Kind> {
        let file = path.rsplit('/').next().unwrap_or(path);
        match file.rsplit_once('.').map(|(_, ending)| ending) {
            Some("json") => Some(Kind::Json),
            Some("mjs") => Some(Kind::Module),
            Some("cjs") => Some(Kind::CommonJs),
            Some("js") | None => Some(self.kind_of_the_folder(path)),
            Some(_) => None,
        }
    }

    fn kind_of_the_folder(&self, path: &str) -> Kind {
        let mut folder = folder_of(path);
        loop {
            let description = inside(folder, DESCRIPTION);
            if self.files.contains_key(&description) {
                return match described(&self.files, &description)["type"].as_str() {
                    Some("module") => Kind::Module,
                    _ => Kind::CommonJs,
                };
            }
            if folder.is_empty() {
                return Kind::CommonJs;
            }
            folder = folder_of(folder);
        }
    }

    fn code(&self, path: &str) -> String {
        let bytes = self.files.get(path).map(Vec::as_slice).unwrap_or_default();
        let code = String::from_utf8_lossy(bytes);
        let code = code.trim_start_matches('\u{feff}');
        match code.strip_prefix("#!") {
            Some(rest) => format!("//{rest}"),
            None => code.to_owned(),
        }
    }
}

fn described(files: &BTreeMap<String, Vec<u8>>, path: &str) -> Json {
    let description = files.get(path);
    description
        .and_then(|bytes| serde_json::from_slice(bytes).ok())
        .unwrap_or_default()
}

fn inside(folder: &str, file: &str) -> String {
    if folder.is_empty() {
        file.to_owned()
    } else {
        format!("{folder}/{file}")
    }
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn joined(folder: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn chosen(table: &Json, wanted: &str, how: How) -> Option<String> {
    let by_path = table
        .as_object()
        .filter(|table| table.keys().any(|key| key.starts_with(['.', '#'])));
    let Some(by_path) = by_path else {
        return (wanted == ".").then(|| target(table, "", how)).flatten();
    };
    if let Some(exact) = by_path.get(wanted) {
        return target(exact, "", how);
    }
    let patterns = by_path.iter().filter_map(|(key, value)| {
        let (before, after) = key.split_once('*')?;
        let star = wanted.strip_prefix(before)?.strip_suffix(after)?;
        Some((before.len(), star, value))
    });
    let (_, star, value) = patterns.max_by_key(|(length, _, _)| *length)?;
    target(value, star, how)
}

fn target(value: &Json, star: &str, how: How) -> Option<String> {
    match value {
        Json::String(path) => filled(path, star),
        Json::Array(all) => all.iter().find_map(|one| target(one, star, how)),
        Json::Object(conditions) => conditions
            .iter()
            .filter(|(condition, _)| how.accepts(condition))
            .find_map(|(_, value)| target(value, star, how)),
        _ => None,
    }
}

fn filled(path: &str, star: &str) -> Option<String> {
    let stars = path.matches('*').count();
    let length = (path.len() - stars).saturating_add(stars.saturating_mul(star.len()));
    (length <= MOST_BYTES_OF_A_PATH).then(|| path.replace('*', star))
}

fn package_and_path(module: &str) -> Option<(&str, &str)> {
    let name = module.find(':')? + 1;
    let after_the_scope = match module[name..].starts_with('@') {
        true => name + module[name..].find('/')? + 1,
        false => name,
    };
    let end = after_the_scope + module[after_the_scope..].find('/')?;
    Some((&module[..end], &module[end + 1..]))
}

fn name_and_part(specifier: &str) -> (&str, &str) {
    let after_the_scope = match specifier.starts_with('@') {
        true => specifier.find('/').map_or(specifier.len(), |at| at + 1),
        false => 0,
    };
    match specifier[after_the_scope..].find('/') {
        Some(at) => {
            let at = after_the_scope + at;
            (&specifier[..at], &specifier[at + 1..])
        }
        None => (specifier, ""),
    }
}

fn is_a_part_of_node(name: &str) -> bool {
    name.starts_with("node:") || PARTS_OF_NODE.contains(&format!(" {name} "))
}

#[derive(Default)]
pub(crate) struct Shelf {
    packages: RefCell<BTreeMap<String, Rc<Shelved>>>,
    run: RefCell<Option<Persistent<Function<'static>>>>,
    is_declaring: Cell<bool>,
    is_running: Cell<bool>,
    entries: Cell<usize>,
}

type Found<T> = std::result::Result<T, String>;

impl Shelf {
    pub(crate) fn add(&self, loaded: LoadedPackages) -> usize {
        let mut packages = self.packages.borrow_mut();
        let mut bytes = 0;
        for (id, package) in loaded.packages {
            packages.entry(id.to_string()).or_insert_with(|| {
                bytes += usize::try_from(package.files.size()).unwrap_or(usize::MAX);
                Rc::new(Shelved::new(package))
            });
        }
        bytes
    }

    pub(crate) fn clear(&self) {
        self.packages.take();
        self.run.take();
    }

    fn package(&self, id: &str) -> Found<Rc<Shelved>> {
        let packages = self.packages.borrow();
        let package = packages.get(id).cloned();
        package.ok_or_else(|| format!("{id} is not loaded"))
    }

    fn place(&self, module: &str) -> Found<(Rc<Shelved>, String)> {
        let (id, path) =
            package_and_path(module).ok_or_else(|| format!("{module} is not in a package"))?;
        Ok((self.package(id)?, path.to_owned()))
    }

    fn start_of(&self, id: &str) -> Found<String> {
        let package = self.package(id)?;
        let path = [How::Require, How::Import]
            .into_iter()
            .find_map(|how| package.offered("", how));
        path.map(|path| format!("{id}/{path}"))
            .ok_or_else(|| format!("{id} has no JavaScript to start with"))
    }

    fn resolve(&self, base: &str, specifier: &str, how: How) -> Found<String> {
        let (id, path) =
            package_and_path(base).ok_or_else(|| format!("{base} is not in a package"))?;
        let package = self.package(id)?;
        if specifier.len() > MOST_BYTES_OF_A_PATH {
            return Err(format!("{id} asks for a name of more than 4 KB"));
        }
        let missing = || format!("{id} has no file for {specifier}");
        let in_this_package =
            |path: Option<String>| path.map(|path| format!("{id}/{path}")).ok_or_else(missing);
        if matches!(specifier, "." | "..")
            || specifier.starts_with("./")
            || specifier.starts_with("../")
        {
            let path = joined(folder_of(path), specifier).ok_or_else(|| {
                format!("{id} asked for {specifier}, which is outside its folder")
            })?;
            return in_this_package(package.file_or_folder(&path));
        }
        if specifier.starts_with('#') {
            let wanted = chosen(&package.about["imports"], specifier, how).ok_or_else(missing)?;
            return match wanted.strip_prefix("./") {
                Some(path) => {
                    in_this_package(joined("", path).and_then(|path| package.file(&path)))
                }
                None if wanted.starts_with('#') => Err(missing()),
                None => self.resolve(base, &wanted, how),
            };
        }
        let (name, part) = name_and_part(specifier);
        if let Some(other) = package.dependencies.get(name) {
            let other = other.to_string();
            let path = self.package(&other)?.offered(part, how);
            return path
                .map(|path| format!("{other}/{path}"))
                .ok_or_else(|| format!("{other} has no file for {specifier}, which {id} needs"));
        }
        if package.about["name"].as_str() == Some(name) {
            return in_this_package(package.offered(part, how));
        }
        Err(if is_a_part_of_node(name) {
            format!("{id} needs {specifier}, a part of Node.js that a script does not have")
        } else {
            format!("{id} needs {specifier}, which is not one of its dependencies")
        })
    }

    fn names_given_by(&self, module: &str) -> BTreeSet<String> {
        let (mut names, mut seen) = (BTreeSet::new(), BTreeSet::new());
        let mut left = vec![module.to_owned()];
        while let Some(module) = left.pop() {
            if !seen.insert(module.clone()) {
                continue;
            }
            let Ok((package, path)) = self.place(&module) else {
                continue;
            };
            if package.kind(&path) != Some(Kind::CommonJs) {
                continue;
            }
            let code = package.code(&path);
            names.extend(names_set_in(&code));
            let others = modules_passed_on_by(&code);
            left.extend(others.filter_map(|other| self.resolve(&module, other, How::Require).ok()));
        }
        names.remove("default");
        names
    }
}

fn name_at_the_start(text: &str) -> Option<&str> {
    let is_of_a_name = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '$');
    let end = text
        .find(|letter| !is_of_a_name(letter))
        .unwrap_or(text.len());
    let name = &text[..end];
    (!name.is_empty() && !name.starts_with(|first: char| first.is_ascii_digit())).then_some(name)
}

fn after_each<'a>(code: &'a str, mark: &'a str) -> impl Iterator<Item = &'a str> {
    code.match_indices(mark)
        .map(move |(at, _)| code[at + mark.len()..].trim_start())
}

fn quoted(text: &str) -> Option<&str> {
    let quote = text
        .chars()
        .next()
        .filter(|first| matches!(first, '"' | '\''))?;
    text[1..].split_once(quote).map(|(inside, _)| inside)
}

fn names_set_in(code: &str) -> BTreeSet<String> {
    let set = after_each(code, "exports.").filter_map(|rest| {
        let name = name_at_the_start(rest)?;
        let value = rest[name.len()..].trim_start().strip_prefix('=')?;
        (!value.starts_with(['=', '>'])).then_some(name)
    });
    let defined = after_each(code, "defineProperty(exports,").filter_map(|rest| {
        name_at_the_start(quoted(rest)?).filter(|name| quoted(rest) == Some(name))
    });
    let listed = names_listed_in(code);
    set.chain(defined)
        .chain(listed)
        .map(str::to_owned)
        .collect()
}

fn names_listed_in(code: &str) -> Vec<&str> {
    const MARK: &str = "module.exports";
    let mut names = Vec::new();
    let mut left = code;
    while let Some(at) = left.find(MARK) {
        left = &left[at + MARK.len()..];
        let list = left.trim_start().strip_prefix('=');
        if let Some(list) = list.and_then(|list| list.trim_start().strip_prefix('{')) {
            let (found, after) = names_of_an_object(list);
            names.extend(found);
            left = after;
        }
    }
    names
}

fn names_of_an_object(text: &str) -> (Vec<&str>, &str) {
    let mut names = Vec::new();
    let (mut depth, mut is_at_a_key) = (0_usize, true);
    for (at, letter) in text.char_indices() {
        match letter {
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' if depth == 0 => return (names, &text[at..]),
            '}' | ']' | ')' => depth -= 1,
            ',' if depth == 0 => is_at_a_key = true,
            letter if letter.is_whitespace() => {}
            _ if is_at_a_key => {
                is_at_a_key = false;
                let name = name_at_the_start(&text[at..]);
                names.extend(name.filter(|name| {
                    let rest = text[at + name.len()..].trim_start();
                    rest.starts_with([',', ':', '}', '('])
                }));
            }
            _ => {}
        }
    }
    (names, "")
}

fn modules_passed_on_by(code: &str) -> impl Iterator<Item = &str> {
    let whole = after_each(code, "module.exports").filter_map(|rest| {
        rest.strip_prefix('=')?
            .trim_start()
            .strip_prefix("require(")
    });
    let stars = ["__exportStar(require(", "__export(require("]
        .into_iter()
        .flat_map(|mark| after_each(code, mark));
    whole.chain(stars).filter_map(quoted)
}

fn missing_module(ctx: &Ctx<'_>, why: &str) -> Error {
    let error = Exception::from_message(ctx.clone(), why);
    error
        .and_then(|error| {
            error.as_object().set("code", NOT_FOUND)?;
            Ok(error.throw())
        })
        .unwrap_or_else(|error| error)
}

fn without_the_code(ctx: &Ctx<'_>, module: &str, error: Error) -> Error {
    if !matches!(error, Error::Exception) {
        return error;
    }
    let reason = ctx.catch();
    let exception = reason
        .as_object()
        .and_then(|reason| Exception::from_object(reason.clone()));
    let is_about_the_code = exception.as_ref().is_some_and(|exception| {
        let name = exception.as_object().get::<_, String>("name");
        name.is_ok_and(|name| name == "SyntaxError")
    });
    if !is_about_the_code {
        return ctx.throw(reason);
    }
    let stack = exception.and_then(|exception| exception.stack());
    let line = stack.as_deref().and_then(|stack| {
        let (_, place) = stack.split_once(&format!("{module}:"))?;
        place.split(':').next()?.trim().parse::<u32>().ok()
    });
    let place = line.map_or_else(String::new, |line| format!(" from line {line}"));
    Exception::throw_message(
        ctx,
        &format!("{module} cannot be read as JavaScript{place}"),
    )
}

pub(crate) fn start_of<'js>(ctx: &Ctx<'js>, state: &State, id: &str) -> Result<String> {
    let start = state.packages().start_of(id);
    start.map_err(|why| missing_module(ctx, &why))
}

pub(crate) fn resolve(ctx: &Ctx<'_>, state: &State, base: &str, specifier: &str) -> Result<String> {
    let found = state.packages().resolve(base, specifier, How::Require);
    found.map_err(|why| missing_module(ctx, &why))
}

fn place_and_kind(
    ctx: &Ctx<'_>,
    state: &State,
    module: &str,
) -> Result<(Rc<Shelved>, String, Kind)> {
    let found = state.packages().place(module).and_then(|(package, path)| {
        let kind = package.kind(&path);
        kind.map(|kind| (package, path, kind))
            .ok_or_else(|| format!("{module} is not JavaScript"))
    });
    found.map_err(|why| missing_module(ctx, &why))
}

pub(crate) fn module<'js>(ctx: &Ctx<'js>, state: &State, name: &str) -> Result<Object<'js>> {
    let (package, path, kind) = place_and_kind(ctx, state, name)?;
    let module = Object::new(ctx.clone())?;
    match kind {
        Kind::Module => module.set("isModule", true)?,
        Kind::Json => module.set("json", package.code(&path))?,
        Kind::CommonJs => {
            let mut options = EvalOptions::default();
            options.strict = false;
            options.filename = Some(name.to_owned());
            let code = format!(
                "(function (global, process) {{ return function (exports, require, module, __filename, __dirname) {{{}\n}}; }})",
                package.code(&path)
            );
            let make: Result<Value<'js>> = ctx.eval_with_options(code, options);
            module.set(
                "make",
                make.map_err(|error| without_the_code(ctx, name, error))?,
            )?;
        }
    }
    Ok(module)
}

struct Turn<'a>(&'a Cell<bool>);

impl<'a> Turn<'a> {
    fn take(flag: &'a Cell<bool>) -> Option<Self> {
        (!flag.replace(true)).then_some(Self(flag))
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

pub(crate) fn run_module<'js>(
    ctx: &Ctx<'js>,
    state: &State,
    name: &str,
    run: Function<'js>,
) -> Result<Value<'js>> {
    let shelf = state.packages();
    let Some(_running) = Turn::take(&shelf.is_running) else {
        let why = format!(
            "{name} is an ES module, and another ES module that is still loading requires it"
        );
        return Err(Exception::throw_message(ctx, &why));
    };
    shelf
        .run
        .borrow_mut()
        .get_or_insert_with(|| Persistent::save(ctx, run));
    let entry = shelf.entries.get();
    shelf.entries.set(entry + 1);
    let wanted = Json::from(name).to_string();
    let declared = {
        let _declaring = Turn::take(&shelf.is_declaring);
        let code = format!("import * as it from {wanted}; export {{ it }};");
        Module::declare(ctx.clone(), format!("{ENTRY}{entry}"), code)?
    };
    let (module, ended) = declared.eval()?;
    let ignore = Function::new(ctx.clone(), || {})?;
    let then: Function<'js> = ended.get("then")?;
    then.call::<_, ()>((This(ended.clone()), ignore.clone(), ignore))?;
    match ended.result::<()>() {
        Some(result) => result?,
        None => {
            let why =
                format!("{name} waits for a promise while it loads, which a package cannot do");
            return Err(Exception::throw_message(ctx, &why));
        }
    }
    module.get("it")
}

#[derive(Clone)]
pub(crate) struct Modules(pub(crate) Rc<State>);

impl Resolver for Modules {
    fn resolve<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> Result<String> {
        let shelf = self.0.packages();
        if !shelf.is_declaring.get() {
            return Err(Exception::throw_message(
                ctx,
                "import() is not there in a script",
            ));
        }
        if base.starts_with(ENTRY) {
            return Ok(name.to_owned());
        }
        let found = shelf.resolve(base, name, How::Import);
        found.map_err(|why| missing_module(ctx, &why))
    }
}

impl Loader for Modules {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> Result<Module<'js, Declared>> {
        let (package, path, kind) = place_and_kind(ctx, &self.0, name)?;
        if kind == Kind::Module {
            let module = Module::declare(ctx.clone(), name, package.code(&path));
            return module.map_err(|error| without_the_code(ctx, name, error));
        }
        let shelf = self.0.packages();
        let mut code = format!(
            "const it = import.meta.run({}); export {{ it as default }};",
            Json::from(name)
        );
        for (at, given) in shelf.names_given_by(name).iter().enumerate() {
            code.push_str(&format!(
                "const of{at} = it?.{given}; export {{ of{at} as {given} }};"
            ));
        }
        let module = Module::declare(ctx.clone(), name, code)?;
        if let Some(run) = shelf.run.borrow().clone() {
            module.meta()?.set("run", run.restore(ctx)?)?;
        }
        Ok(module)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn a_file_with_many_lists_that_never_close_is_read_once() {
        let code = "module.exports = {a, ".repeat(40_000);
        let started = Instant::now();
        let names = names_set_in(&code);
        assert!(names.contains("a"));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn every_list_of_names_counts() {
        let code = "module.exports = { one, two: 2 }; module.exports = { three() {} };";
        let names = names_set_in(code);
        assert_eq!(
            names.into_iter().collect::<Vec<_>>(),
            ["one", "three", "two"]
        );
    }
}
