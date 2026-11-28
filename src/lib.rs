mod checker;
mod generator;
mod source;

use anyhow::{ensure, Context, Result};
use checker::Checker;
use clap::Args;
use generator::Generator;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::PathBuf};

/// Controls the generated Draft-07 schema and the tsrs checker.
#[derive(Args, Debug, Clone)]
pub struct Settings {
    /// Append a stable source-location hash to symbol names
    #[arg(long = "uniqueNames")]
    pub unique_names: bool,
    /// Describe callable types with the typeof extension keyword
    #[arg(long = "useTypeOfKeyword")]
    pub type_of: bool,
    /// Schema overrides keyed by declaration name (JSON object)
    #[arg(long,value_parser=parse_overrides)]
    pub overrides: Option<Value>,
    /// Include all configured overrides in definitions
    #[arg(long)]
    pub include_all_overrides: bool,
    /// Limit wildcard output to the program root files
    #[arg(long)]
    pub root_files_only: bool,
    /// Register ts-node when resolving require() JSDoc annotations
    #[arg(long = "tsNodeRegister")]
    pub ts_node: bool,
    /// Include required fields
    #[arg(long)]
    pub required: bool,
    /// Close objects without an index signature
    #[arg(long = "noExtraProps")]
    pub closed: bool,
    /// Put the root definition behind a reference
    #[arg(long = "topRef")]
    pub top_ref: bool,
    /// Share definitions for named type aliases
    #[arg(long = "aliasRefs")]
    pub alias_refs: bool,
    /// Generate shared definitions (recursive edges still use references)
    #[arg(long = "refs",default_value_t=true, action=clap::ArgAction::Set)]
    pub refs: bool,
    /// Emit propertyOrder in checker declaration order
    #[arg(long = "propOrder")]
    pub property_order: bool,
    /// Emit an empty defaultProperties list
    #[arg(long = "defaultProps")]
    pub default_props: bool,
    /// Additional JSDoc tags to copy into schemas
    #[arg(long = "validationKeywords",num_args=1..)]
    pub validation_keywords: Vec<String>,
    /// Use singleton enums for constants
    #[arg(long = "constAsEnum")]
    pub const_as_enum: bool,
    /// Include titles for properties and definitions
    #[arg(long)]
    pub titles: bool,
    /// Default schema type for TypeScript number
    #[arg(long = "defaultNumberType",default_value="number",value_parser=["number","integer"])]
    pub number: String,
    /// Exclude private class fields
    #[arg(long = "excludePrivate")]
    pub exclude_private: bool,
    /// Reject Date properties
    #[arg(long = "rejectDateType")]
    pub reject_date: bool,
    /// Schema identifier
    #[arg(long)]
    pub id: Option<String>,
    /// Enable strict null checking for a standalone file
    #[arg(long = "strictNullChecks")]
    pub strict: bool,
    /// Continue despite TypeScript diagnostics
    #[arg(long = "ignoreErrors")]
    pub ignore_errors: bool,
    /// Path to the tsrs compiler
    #[arg(long, env = "TS_RUST_BIN")]
    pub checker: Option<PathBuf>,
}

fn parse_overrides(input: &str) -> Result<Value, String> {
    let value: Value =
        serde_json::from_str(input).map_err(|e| format!("invalid override JSON: {e}"))?;
    if !value.is_object() {
        return Err("expected a map of schema overrides".into());
    }
    Ok(value)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            unique_names: false,
            type_of: false,
            overrides: None,
            include_all_overrides: false,
            root_files_only: false,
            ts_node: false,
            required: false,
            closed: false,
            top_ref: false,
            alias_refs: false,
            refs: true,
            property_order: false,
            default_props: false,
            validation_keywords: vec![],
            const_as_enum: false,
            titles: false,
            number: "number".into(),
            exclude_private: false,
            reject_date: false,
            id: None,
            strict: false,
            ignore_errors: false,
            checker: None,
        }
    }
}

fn checker_binary(settings: &Settings) -> PathBuf {
    if let Some(exe) = settings
        .checker
        .clone()
        .or_else(|| std::env::var_os("TS_RUST_BIN").map(PathBuf::from))
    {
        return exe;
    }
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    let abi = if cfg!(all(target_os = "linux", target_env = "musl")) {
        "-musl"
    } else if cfg!(target_os = "linux") {
        "-gnu"
    } else {
        ""
    };
    let bin = if cfg!(windows) { "tsrs.exe" } else { "tsrs" };
    if let Ok(cwd) = std::env::current_dir() {
        for dir in cwd.ancestors() {
            let exe = dir.join(format!("node_modules/@tsrs/{platform}-{arch}{abi}/{bin}"));
            if exe.is_file() {
                return exe;
            }
        }
    }
    bin.into()
}

fn entries(
    api: &mut Checker,
    settings: &Settings,
    root_only: bool,
) -> Result<Vec<(String, String, Value)>> {
    let files = if root_only {
        api.roots.clone()
    } else {
        api.files.clone()
    };
    let mut result = Vec::new();
    for file in files {
        let path = file.as_str().context("missing filename")?;
        let declarations = api.source(path)?.declarations();
        for (position, pos) in declarations {
            let sym = api.query(
                "getSymbolAtPosition",
                json!({"file":file,"position":position}),
            )?;
            if sym.is_null() {
                continue;
            }
            let qualified =
                api.query("getFullyQualifiedName", json!({"symbol":sym["reference"]}))?;
            let full = qualified.as_str().context("missing symbol name")?;
            let name = full.rsplit_once("\".").map_or(full, |(_, short)| short);
            let key = if settings.unique_names {
                let relative = pathdiff::diff_paths(path, std::env::current_dir()?)
                    .context("could not relativize declaration")?;
                // Upstream snapshots use slash-separated declaration paths.
                let relative = relative
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/");
                let hash = format!("{:x}", md5::compute(format!("{relative}{pos}")));
                format!("{name}.{}", &hash[..8])
            } else {
                name.to_owned()
            };
            result.push((key, name.to_owned(), sym));
        }
    }
    Ok(result)
}

fn open(input: &std::path::Path, settings: &Settings) -> Result<Checker> {
    Checker::open(
        &checker_binary(settings),
        input,
        settings.strict,
        settings.ignore_errors,
    )
}

pub fn list_symbols(input: impl AsRef<std::path::Path>, settings: &Settings) -> Result<Value> {
    let mut api = open(input.as_ref(), settings)?;
    let symbols = entries(&mut api, settings, false)?
        .into_iter()
        .map(|(name, type_name, _)| json!({"name":name,"typeName":type_name}))
        .collect::<Vec<_>>();
    Ok(json!(symbols))
}

/// Generate one schema, or a definitions document when symbol is "*".
pub fn generate_schema(
    input: impl AsRef<std::path::Path>,
    symbol: &str,
    args: &Settings,
) -> Result<Value> {
    ensure!(
        matches!(args.number.as_str(), "integer" | "number"),
        "invalid default number type"
    );
    let mut api = open(input.as_ref(), args)?;
    let mut definitions = serde_json::Map::new();
    if let Some(overrides) = args.overrides.as_ref().and_then(Value::as_object) {
        if args.include_all_overrides || symbol == "*" {
            definitions.extend(overrides.clone());
        }
        if let Some(root) = overrides.get(symbol) {
            return finish_schema(root.clone(), definitions, args);
        }
    }
    let all = entries(&mut api, args, args.root_files_only && symbol == "*")?;
    let keys = all
        .iter()
        .map(|(key, _, sym)| (sym["reference"].to_string(), key.clone()))
        .collect();
    let mut roots: BTreeMap<String, Value> = BTreeMap::new();
    for (key, name, sym) in all {
        if symbol == "*" || key == symbol || name == symbol {
            if let Some(previous) = roots.insert(key.clone(), sym.clone()) {
                ensure!(
                    previous["reference"] == sym["reference"],
                    "ambiguous declaration {key}"
                );
            }
        }
    }
    ensure!(
        symbol == "*" || roots.len() <= 1,
        "ambiguous declaration {symbol}"
    );
    ensure!(
        !roots.is_empty(),
        "no declaration matching {symbol} in project root files"
    );
    let mut generator = Generator::new(&mut api, args, keys);
    let mut schema = json!({});
    for (name, declaration) in roots {
        let def = generator
            .root(&name, &declaration, args.top_ref || symbol == "*")
            .with_context(|| format!("converting {name}"))?;
        if symbol != "*" {
            schema = def;
        }
    }
    for (name, definition) in generator.definitions {
        definitions.entry(name).or_insert(definition);
    }
    finish_schema(schema, definitions, args)
}

fn finish_schema(
    mut schema: Value,
    definitions: serde_json::Map<String, Value>,
    args: &Settings,
) -> Result<Value> {
    ensure!(schema.is_object(), "root schema must be an object");
    schema["$schema"] = json!("http://json-schema.org/draft-07/schema#");
    if let Some(id) = &args.id {
        schema["$id"] = json!(id);
    }
    if !definitions.is_empty() {
        schema["definitions"] = json!(definitions);
    }
    Ok(schema)
}
