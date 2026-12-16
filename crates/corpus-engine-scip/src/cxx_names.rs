// SPDX-License-Identifier: AGPL-3.0-or-later
//! Names from scip-clang's symbol spelling (corpus-engine-core, past upstream,
//! 2026-12-04; not in commonwealth-ai).
//!
//! The upstream reader, `scip_proto::extract_symbol_name`, cuts the last
//! `/`, `#` or `.` segment off the symbol string. rust-analyzer's symbols
//! survive that; scip-clang's do not. Its package fields are the placeholders
//! `. . $`, so a top-level function reads ` $ foo(hash)`. A method keeps its
//! `(hash)` disambiguator. A namespace (`std/`) reads as the empty string, and
//! a macro's symbol is its definition's position (`` `ggml/src/x.c:13:9`! ``).
//! Measured on llama.cpp 918fe468 (graph 1, 2026-12-04): 4,098 of 36,545
//! symbols and 342,203 of 594,861 refs did not reopen to their name.
//!
//! This module reads the symbol by the SCIP grammar instead
//! (<https://github.com/sourcegraph/scip/blob/main/scip.proto>, `Symbol`):
//! `<scheme> ' ' <manager> ' ' <package-name> ' ' <version> ' ' <descriptor>+`,
//! a descriptor being an identifier (simple, or backtick-escaped with ``` `` ```
//! for a backtick) and its suffix. The stored name is the last descriptor's
//! identifier without its disambiguator or template arguments. A macro's name
//! is read from its definition position in the source. Symbols scip-clang
//! synthesizes, which have no name in the source (file scopes, anonymous
//! namespaces, anonymous types, a lambda's call operator), are left out and
//! counted ([`Omission`]), never stored with an empty or invented name.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::source_text::SourceText;

/// The scheme scip-clang writes on every global symbol.
pub const SCHEME: &str = "cxx";

/// What a descriptor's suffix says it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Suffix {
    /// `name/`
    Namespace,
    /// `name#`
    Type,
    /// `name.`
    Term,
    /// `name(disambiguator).`
    Method,
    /// `name!`
    Macro,
    /// `name:`
    Meta,
    /// `[name]`
    TypeParameter,
    /// `(name)`
    Parameter,
}

/// One descriptor: its identifier, unescaped, and its suffix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Descriptor {
    pub name: String,
    pub suffix: Suffix,
}

/// The descriptors of a global SCIP symbol, or `None` for a local or a
/// symbol that does not follow the grammar.
pub fn descriptors(symbol: &str) -> Option<Vec<Descriptor>> {
    if symbol.starts_with("local ") {
        return None;
    }
    let chars: Vec<char> = symbol.chars().collect();
    let mut i = 0;
    // Four space-terminated fields; a space inside a field is doubled.
    for _ in 0..4 {
        loop {
            match chars.get(i) {
                None => return None,
                Some(' ') if chars.get(i + 1) == Some(&' ') => i += 2,
                Some(' ') => {
                    i += 1;
                    break;
                }
                Some(_) => i += 1,
            }
        }
    }
    let mut out = Vec::new();
    while i < chars.len() {
        match chars[i] {
            '[' => {
                let (name, next) = identifier(&chars, i + 1)?;
                if chars.get(next) != Some(&']') {
                    return None;
                }
                out.push(Descriptor {
                    name,
                    suffix: Suffix::TypeParameter,
                });
                i = next + 1;
            }
            '(' => {
                let (name, next) = identifier(&chars, i + 1)?;
                if chars.get(next) != Some(&')') {
                    return None;
                }
                out.push(Descriptor {
                    name,
                    suffix: Suffix::Parameter,
                });
                i = next + 1;
            }
            _ => {
                let (name, next) = identifier(&chars, i)?;
                let (suffix, after) = match chars.get(next)? {
                    '/' => (Suffix::Namespace, next + 1),
                    '#' => (Suffix::Type, next + 1),
                    '.' => (Suffix::Term, next + 1),
                    '!' => (Suffix::Macro, next + 1),
                    ':' => (Suffix::Meta, next + 1),
                    '(' => {
                        let close = (next + 1..chars.len()).find(|&j| chars[j] == ')')?;
                        if chars.get(close + 1) != Some(&'.') {
                            return None;
                        }
                        (Suffix::Method, close + 2)
                    }
                    _ => return None,
                };
                out.push(Descriptor { name, suffix });
                i = after;
            }
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// An identifier at `start`: backtick-escaped, or a run of
/// `[A-Za-z0-9_+$-]`. Returns it unescaped and the index after it.
fn identifier(chars: &[char], start: usize) -> Option<(String, usize)> {
    if chars.get(start) == Some(&'`') {
        let mut name = String::new();
        let mut i = start + 1;
        loop {
            match chars.get(i)? {
                '`' if chars.get(i + 1) == Some(&'`') => {
                    name.push('`');
                    i += 2;
                }
                '`' => return Some((name, i + 1)),
                c => {
                    name.push(*c);
                    i += 1;
                }
            }
        }
    }
    let end = (start..chars.len())
        .find(|&j| !(chars[j].is_alphanumeric() || matches!(chars[j], '_' | '+' | '-' | '$')))
        .unwrap_or(chars.len());
    if end == start {
        return None;
    }
    Some((chars[start..end].iter().collect(), end))
}

/// Why a symbol, or a reference to it, is left out of the graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Omission {
    /// `` `<file>/path`/ ``: scip-clang's scope for a file's internal-linkage
    /// names, defined at (0, 0) where no source token names it. No symbol
    /// row; as a caller it encloses its whole file and is named by the path
    /// (a prototype in a header, a declaration at file scope).
    FileScope,
    /// `` `$anonymous_namespace_path`/ ``: `namespace { … }` has no name.
    AnonymousNamespace,
    /// `$anonymous_type_N#`: an unnamed struct, union, enum or lambda class.
    AnonymousType,
    /// `` $anonymous_type_N#`operator()`(…). ``: a lambda's call operator.
    Lambda,
    /// A macro whose definition position could not be read in the source
    /// (scip-clang writes `<external>/<hash>/…` for a system header and
    /// `<built-in>` for a predefined macro), referenced where its token
    /// could not be read either.
    MacroNotReadable,
    /// A reference inside no definition whose extent is known. Upstream
    /// drops such a reference silently; it is counted, for every indexer.
    /// (scip-clang's file scope and scip-python's module enclose their whole
    /// document, so for them it is rare.)
    NoEnclosingDefinition,
    /// A reference whose only enclosing definitions are scopes left out
    /// above (an anonymous namespace, a file scope, an anonymous type):
    /// upstream would have named one of them its caller.
    OnlyInUnnamedScope,
    /// A global symbol that does not follow the SCIP grammar.
    Unparsed,
    /// A row in a file under the build directory: generated by the build,
    /// not in the commit (recorded by `scip_export`, not by this module).
    Generated,
    /// Any indexer: a symbol listed in a document with no definition
    /// occurrence there. Upstream stored it at line 0, an address that looks
    /// real and is not; references to it keep their rows.
    NoDefinitionInRepo,
    /// Any indexer: a local (`local N`) whose definition token could not be
    /// read in the source, so it has no name a reader can check. Its symbol
    /// row and the references to it are left out.
    LocalWithoutName,
    /// scip-python: a module symbol (`…/__init__:`) whose definition line
    /// does not hold the module's name. scip-python defines a module at
    /// (0, 0), where its name is not written.
    ModuleNameNotAtDefinition,
    /// scip-python: a reference whose symbol is a function, term or type
    /// named one thing while the source at the reference spells another, and
    /// no `as` alias in the file explains it. scip-python 0.6.8 writes the
    /// symbol it resolved first for later names in the same import list or
    /// attribute chain (`os.path.join` and `os.path.isdir` both written as
    /// `posixpath/dirname().`), so the row would be false.
    ScipPythonWrongSymbol,
    /// scip-clang: a `make_unique<T>(…)` or `make_shared<T>(…)` whose
    /// argument count more than one of T's written constructors admits, so
    /// the constructor it runs is not known from the source; no row to a
    /// constructor is made for it (the type's row stands).
    ForwardedConstructorAmbiguous,
    /// scip-clang: a reference to a symbol with internal-linkage definitions
    /// in several files, none or several of them visible from the
    /// reference's file: its row names the unqualified symbol, which no
    /// definition carries. Counted, not dropped (the row is kept).
    InternalDefinitionUnresolved,
}

impl Omission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FileScope => "file-scope",
            Self::AnonymousNamespace => "anonymous-namespace",
            Self::AnonymousType => "anonymous-type",
            Self::Lambda => "lambda",
            Self::MacroNotReadable => "macro-not-readable",
            Self::NoEnclosingDefinition => "no-enclosing-definition",
            Self::OnlyInUnnamedScope => "only-in-unnamed-scope",
            Self::Unparsed => "unparsed",
            Self::Generated => "generated",
            Self::NoDefinitionInRepo => "no-definition-in-repo",
            Self::LocalWithoutName => "local-without-name",
            Self::ModuleNameNotAtDefinition => "module-name-not-at-definition",
            Self::ScipPythonWrongSymbol => "scip-python-wrong-symbol",
            Self::ForwardedConstructorAmbiguous => "forwarded-constructor-ambiguous",
            Self::InternalDefinitionUnresolved => "internal-definition-unresolved",
        }
    }
}

/// Rows left out of an export, by reason.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Omissions(pub BTreeMap<&'static str, OmittedRows>);

/// How many symbol and reference rows one reason left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct OmittedRows {
    pub symbols: usize,
    pub refs: usize,
}

impl Omissions {
    pub fn symbols(&mut self, why: Omission, n: usize) {
        self.0.entry(why.as_str()).or_default().symbols += n;
    }
    pub fn refs(&mut self, why: Omission, n: usize) {
        self.0.entry(why.as_str()).or_default().refs += n;
    }
    pub fn merge(&mut self, other: &Omissions) {
        for (why, rows) in &other.0 {
            let entry = self.0.entry(why).or_default();
            entry.symbols += rows.symbols;
            entry.refs += rows.refs;
        }
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What a symbol is called, or why it has no row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CxxName {
    Name(String),
    /// `local N`, spelled as upstream spells every indexer's locals.
    Local(String),
    Omit(Omission),
}

/// Names scip-clang symbols, reading macro names from the source under the
/// index's project root. Memoized: a symbol is named once per index.
pub struct CxxNamer {
    source: SourceText,
    memo: HashMap<String, CxxName>,
}

impl CxxNamer {
    /// `project_root` is the index's `Metadata.project_root`, a `file://` URI.
    pub fn new(project_root: &str) -> Self {
        Self {
            source: SourceText::new(project_root),
            memo: HashMap::new(),
        }
    }

    pub fn name(&mut self, symbol: &str) -> CxxName {
        if let Some(known) = self.memo.get(symbol) {
            return known.clone();
        }
        let named = self.name_uncached(symbol);
        self.memo.insert(symbol.to_string(), named.clone());
        named
    }

    /// The name of a reference's target. As [`Self::name`], except a macro
    /// whose definition cannot be read (a system header's, a built-in) is
    /// named by its token at the reference's own range in `doc_path`, which
    /// is the macro's name as written there.
    pub fn name_reference(&mut self, symbol: &str, doc_path: &str, range: &[i32]) -> CxxName {
        match self.name(symbol) {
            CxxName::Omit(Omission::MacroNotReadable) => {
                match self.source.token_at(doc_path, range) {
                    Some(name) => CxxName::Name(name),
                    None => CxxName::Omit(Omission::MacroNotReadable),
                }
            }
            named => named,
        }
    }

    fn name_uncached(&mut self, symbol: &str) -> CxxName {
        if symbol.starts_with("local ") {
            return CxxName::Local(symbol.to_string());
        }
        let Some(descs) = descriptors(symbol) else {
            return CxxName::Omit(Omission::Unparsed);
        };
        let Some(last) = descs.last() else {
            return CxxName::Omit(Omission::Unparsed);
        };
        let owner = descs.len().checked_sub(2).map(|i| &descs[i]);
        if last.name.starts_with("<file>/") {
            return CxxName::Omit(Omission::FileScope);
        }
        if last.name.starts_with("$anonymous_namespace_") {
            return CxxName::Omit(Omission::AnonymousNamespace);
        }
        if last.name.starts_with("$anonymous_type_") {
            return CxxName::Omit(Omission::AnonymousType);
        }
        if last.name == "operator()"
            && owner.is_some_and(|o| o.name.starts_with("$anonymous_type_"))
        {
            return CxxName::Omit(Omission::Lambda);
        }
        if last.suffix == Suffix::Macro {
            if let Some((path, line, col)) = position(&last.name) {
                return match self.identifier_at(path, line, col) {
                    Some(name) => CxxName::Name(name),
                    None => CxxName::Omit(Omission::MacroNotReadable),
                };
            }
        }
        CxxName::Name(plain(&last.name).to_string())
    }

    /// The identifier starting at 1-based `line`:`col` of `path`.
    fn identifier_at(&mut self, path: &str, line: usize, col: usize) -> Option<String> {
        let text = self.source.line(path, line.checked_sub(1)?)?;
        let tail = text.get(col.checked_sub(1)?..)?;
        let name: String = tail
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        is_identifier(&name).then_some(name)
    }
}

/// A C identifier: `[A-Za-z_][A-Za-z0-9_]*`.
fn is_identifier(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// scip-python's name for a module, or `None` for any other symbol.
///
/// scip-python spells a module `` `pkg.mod`/__init__: `` (its descriptor)
/// and a reference to the module's namespace `` `pkg.mod`/ ``. Upstream's
/// reader names the first `__init__:` and the second the empty string. A
/// module's name is the last component of its dotted path (`mod`, `os`), the
/// word an `import` statement spells (corpus-engine-core, 2026-12-04).
pub fn scip_python_module_name(symbol: &str) -> Option<String> {
    if !symbol.starts_with("scip-python ") {
        return None;
    }
    let descs = descriptors(symbol)?;
    let namespace = match descs.as_slice() {
        [.., ns, init]
            if ns.suffix == Suffix::Namespace
                && init.suffix == Suffix::Meta
                && init.name == "__init__" =>
        {
            ns
        }
        [.., ns] if ns.suffix == Suffix::Namespace => ns,
        _ => return None,
    };
    let name = namespace.name.rsplit('.').next().unwrap_or(&namespace.name);
    (!name.is_empty()).then(|| name.to_string())
}

/// Whether `symbol` is a scip-python global naming a function or method, a
/// term or a type: a symbol whose name the source spells at every reference
/// to it (an import alias aside). Modules, namespaces, parameters and locals
/// are not.
pub fn is_scip_python_named_global(symbol: &str) -> bool {
    symbol.starts_with("scip-python ")
        && descriptors(symbol).is_some_and(|descs| {
            descs
                .last()
                .is_some_and(|d| matches!(d.suffix, Suffix::Method | Suffix::Term | Suffix::Type))
        })
}

/// A macro's positional identifier, `path:line:col`, split.
fn position(name: &str) -> Option<(&str, usize, usize)> {
    let mut parts = name.rsplitn(3, ':');
    let col = parts.next()?.parse().ok()?;
    let line = parts.next()?.parse().ok()?;
    let path = parts.next()?;
    Some((path, line, col))
}

/// An identifier without template arguments: `graph<iswa>` -> `graph`,
/// `~proxy<T>` -> `~proxy`. An operator keeps its spelling (`operator<=`).
fn plain(name: &str) -> &str {
    if name.starts_with("operator") {
        return name;
    }
    match name.find('<') {
        Some(cut) if cut > 0 => &name[..cut],
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(symbol: &str) -> CxxName {
        CxxNamer::new("").name(symbol)
    }

    #[test]
    fn a_top_level_function_is_its_identifier_without_the_disambiguator() {
        assert_eq!(
            named("cxx . . $ ggml_gallocr_free(ea34cf5d38159f3b)."),
            CxxName::Name("ggml_gallocr_free".into())
        );
    }

    #[test]
    fn members_types_and_namespaces_are_their_last_identifier() {
        assert_eq!(
            named("cxx . . $ server_context_impl#init(c9857a73d68e59ba)."),
            CxxName::Name("init".into())
        );
        assert_eq!(
            named("cxx . . $ httplib/detail/UrlComponents#path."),
            CxxName::Name("path".into())
        );
        assert_eq!(
            named("cxx . . $ nlohmann/json_abi_v3_12_0/ordered_map#iterator#"),
            CxxName::Name("iterator".into())
        );
        assert_eq!(named("cxx . . $ std/"), CxxName::Name("std".into()));
        assert_eq!(named("cxx . . $ ggml/cpu/"), CxxName::Name("cpu".into()));
    }

    #[test]
    fn escaped_identifiers_are_unescaped_and_lose_template_arguments() {
        assert_eq!(
            named("cxx . . $ llama_kv_cache#`~llama_kv_cache`(ced63f7c635d850d)."),
            CxxName::Name("~llama_kv_cache".into())
        );
        assert_eq!(
            named("cxx . . $ llama_model_phi3#graph#`graph<iswa>`(eeff888c2759cf0a)."),
            CxxName::Name("graph".into())
        );
        assert_eq!(
            named("cxx . . $ nlohmann/json_abi_v3_12_0/`operator<=`(2ab6a57060aed4fa)."),
            CxxName::Name("operator<=".into())
        );
        assert_eq!(named("cxx . . $ `a``b`#"), CxxName::Name("a`b".into()));
    }

    #[test]
    fn synthesized_scopes_are_left_out_by_reason() {
        assert_eq!(
            named("cxx . . $ `<file>/ggml/src/ggml-alloc.c`/"),
            CxxName::Omit(Omission::FileScope)
        );
        assert_eq!(
            named("cxx . . $ `$anonymous_namespace_src/llama-moe-cache.cpp`/"),
            CxxName::Omit(Omission::AnonymousNamespace)
        );
        assert_eq!(
            named("cxx . . $ ggml_cpu_init(49f6e7a06ebc5aa8).$anonymous_type_0#"),
            CxxName::Omit(Omission::AnonymousType)
        );
        assert_eq!(
            named("cxx . . $ f(1).$anonymous_type_0#`operator()`(ae3820356af94c9b)."),
            CxxName::Omit(Omission::Lambda)
        );
        // A field of an anonymous type has a name of its own.
        assert_eq!(
            named("cxx . . $ f(1).$anonymous_type_1#passthrough_case#"),
            CxxName::Name("passthrough_case".into())
        );
    }

    #[test]
    fn locals_keep_upstreams_spelling_and_junk_is_unparsed() {
        assert_eq!(named("local 409"), CxxName::Local("local 409".into()));
        assert_eq!(named("cxx . . $ "), CxxName::Omit(Omission::Unparsed));
        assert_eq!(named("not a symbol"), CxxName::Omit(Omission::Unparsed));
    }

    #[test]
    fn a_macro_is_named_from_its_definition_in_the_source() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("ggml/src")).unwrap();
        std::fs::write(
            dir.path().join("ggml/src/ggml-alloc.c"),
            "#include <x.h>\n\n#define MAX(a, b) ((a) > (b) ? (a) : (b))\n",
        )
        .unwrap();
        let uri = format!("file://{}", dir.path().display());
        let mut namer = CxxNamer::new(&uri);
        assert_eq!(
            namer.name("cxx . . $ `ggml/src/ggml-alloc.c:3:9`!"),
            CxxName::Name("MAX".into())
        );
        // A position on no identifier, a missing file, and no project root
        // are each left out, never guessed.
        assert_eq!(
            namer.name("cxx . . $ `ggml/src/ggml-alloc.c:3:1`!"),
            CxxName::Omit(Omission::MacroNotReadable)
        );
        assert_eq!(
            namer.name("cxx . . $ `ggml/src/gone.c:1:9`!"),
            CxxName::Omit(Omission::MacroNotReadable)
        );
        assert_eq!(
            named("cxx . . $ `ggml/src/ggml-alloc.c:3:9`!"),
            CxxName::Omit(Omission::MacroNotReadable)
        );
    }

    #[test]
    fn an_unreadable_macro_is_named_by_its_token_where_it_is_used() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.c"), "int f(void) {\n  assert(1);\n}\n").unwrap();
        let mut namer = CxxNamer::new(&format!("file://{}", dir.path().display()));
        let external = "cxx . . $ `<external>/4398592474888995393/assert.h:74:11`!";
        assert_eq!(
            namer.name(external),
            CxxName::Omit(Omission::MacroNotReadable)
        );
        assert_eq!(
            namer.name_reference(external, "a.c", &[1, 2, 8]),
            CxxName::Name("assert".into())
        );
        // A range that covers no identifier is not guessed at.
        assert_eq!(
            namer.name_reference(external, "a.c", &[1, 2, 9]),
            CxxName::Omit(Omission::MacroNotReadable)
        );
        // Anything else is named as `name` names it.
        assert_eq!(
            namer.name_reference("cxx . . $ g(1).", "a.c", &[1, 2, 8]),
            CxxName::Name("g".into())
        );
    }

    #[test]
    fn a_scip_python_module_is_named_by_the_last_part_of_its_path() {
        let m = scip_python_module_name;
        assert_eq!(
            m("scip-python python python-stdlib 3.8 os/__init__:"),
            Some("os".into())
        );
        assert_eq!(
            m("scip-python python llama-cpp-scripts 0.0.0 `conversion.base`/__init__:"),
            Some("base".into())
        );
        // A reference to the module's namespace, which upstream named "".
        assert_eq!(
            m("scip-python python llama-cpp-scripts 0.0.0 `conversion.base`/"),
            Some("base".into())
        );
        assert_eq!(
            m("scip-python python llama-cpp-scripts 0.0.0 convert_lora_to_gguf/"),
            Some("convert_lora_to_gguf".into())
        );
        // Anything else is not a module.
        assert_eq!(m("scip-python python p 0.1 m/f()."), None);
        assert_eq!(m("scip-python python p 0.1 m/C#__init__()."), None);
        assert_eq!(m("rust-analyzer cargo c 0.1.0 m/"), None);
        assert_eq!(m("local 3"), None);
    }

    #[test]
    fn the_grammar_reads_every_descriptor_form() {
        let descs = descriptors("cxx m p v ns/T#[X](y)f(0).m!k:").unwrap();
        let suffixes: Vec<Suffix> = descs.iter().map(|d| d.suffix).collect();
        assert_eq!(
            suffixes,
            vec![
                Suffix::Namespace,
                Suffix::Type,
                Suffix::TypeParameter,
                Suffix::Parameter,
                Suffix::Method,
                Suffix::Macro,
                Suffix::Meta
            ]
        );
        assert_eq!(descriptors("a  b c d e f/").unwrap()[0].name, "f");
    }
}
