use crate::{
    checker::{list, Checker},
    Settings,
};
use anyhow::{bail, ensure, Context, Result};
use percent_encoding::{utf8_percent_encode, AsciiSet};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

const STRING: u64 = 32;
const NUMBER: u64 = 64;
const BOOL: u64 = 256;
const STR_LITERAL: u64 = 1024;
const NUM_LITERAL: u64 = 2048;
const BOOL_LITERAL: u64 = 8192;
const UNDEFINED: u64 = 4;
const NEVER: u64 = 262144;
const OBJECT: u64 = 1048576;
const TEMPLATE: u64 = 4194304;
const UNION: u64 = 134217728;
const INTERSECTION: u64 = 268435456;
const OPTIONAL: u64 = 16777216;
const FRAGMENT: &AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

fn flags(v: &Value) -> u64 {
    v["flags"].as_u64().unwrap_or(0)
}
fn reference(name: &str, id: Option<&String>) -> Value {
    let pointer = name.replace('~', "~0").replace('/', "~1");
    json!({"$ref":format!("{}#/definitions/{}",id.map_or("",String::as_str),utf8_percent_encode(&pointer,FRAGMENT))})
}

pub struct Generator<'a> {
    api: &'a mut Checker,
    args: &'a Settings,
    names: HashMap<u64, String>,
    declaration_names: HashMap<String, String>,
    owners: HashMap<String, u64>,
    active: HashSet<u64>,
    referenced: HashSet<u64>,
    pub definitions: Map<String, Value>,
}

impl<'a> Generator<'a> {
    pub fn new(
        api: &'a mut Checker,
        args: &'a Settings,
        declaration_names: HashMap<String, String>,
    ) -> Self {
        Self {
            api,
            declaration_names,
            args,
            names: HashMap::new(),
            owners: HashMap::new(),
            active: HashSet::new(),
            referenced: HashSet::new(),
            definitions: Map::new(),
        }
    }

    fn name(&mut self, id: u64, preferred: String) -> String {
        self.names
            .entry(id)
            .or_insert_with(|| {
                let mut name = preferred.clone();
                let mut index = 0;
                while self.owners.contains_key(&name) {
                    index += 1;
                    name = format!("{preferred}_{index}");
                }
                self.owners.insert(name.clone(), id);
                name
            })
            .clone()
    }

    pub fn root(&mut self, name: &str, sym: &Value, top: bool) -> Result<Value> {
        let ty = self.symbol_query("getDeclaredTypeOfSymbol", sym)?;
        let id = ty["id"].as_u64().context("missing declared type")?;
        // Different aliases can name the same interned primitive or object type.
        let mut preferred = name.to_owned();
        if !self.args.alias_refs && !self.args.unique_names {
            let display = self.query("typeToString", &ty)?;
            let text = normalize_type_name(display.as_str().unwrap_or(name));
            if self.declaration_names.values().any(|n| n == &text) {
                preferred = text;
            }
        }
        let canonical = self.name(id, preferred);
        let mut schema = self.convert(&ty, true)?;
        self.annotate(sym, &mut schema)?;
        if top {
            if canonical != name && self.owners.get(name).is_some_and(|owner| *owner != id) {
                bail!("definition name collision: {name}")
            }
            self.owners.insert(name.to_owned(), id);
            let key = if self.args.top_ref { &canonical } else { name };
            self.definitions.insert(key.to_owned(), schema);
            return Ok(reference(key, self.args.id.as_ref()));
        }
        if self.referenced.contains(&id) {
            self.definitions.insert(canonical.clone(), schema.clone());
            let mut result = reference(&canonical, self.args.id.as_ref());
            if let Some(desc) = schema.get("description") {
                result["description"] = desc.clone();
            }
            return Ok(result);
        }
        Ok(schema)
    }

    fn symbol_query(&mut self, method: &str, symbol: &Value) -> Result<Value> {
        self.api
            .query(method, json!({"symbol":symbol["reference"]}))
    }
    fn query(&mut self, method: &str, ty: &Value) -> Result<Value> {
        self.api.query(method, json!({"type":ty["id"]}))
    }
    fn property(&mut self, method: &str, ty: &Value) -> Result<Value> {
        self.api.query(method, json!({"objectId":ty["id"]}))
    }

    fn convert(&mut self, ty: &Value, root: bool) -> Result<Value> {
        let id = ty["id"].as_u64().context("missing type ID")?;
        let f = flags(ty);

        if !ty["aliasSymbol"].is_null() {
            let alias = self.property("getAliasSymbolOfType", ty)?;
            if matches!(alias["name"].as_str(), Some("Readonly" | "Mutable"))
                && ty["aliasTypeArguments"][0].is_number()
            {
                let types = self.property("getAliasTypeArgumentsOfType", ty)?;
                return self.convert(&types[0], root);
            }
        }
        let track = f & (OBJECT | UNION | INTERSECTION | 32768) != 0
            || (self.args.alias_refs && !ty["aliasSymbol"].is_null());
        if !track {
            return self.body(ty);
        }
        let name = if let Some(name) = self.names.get(&id) {
            name.clone()
        } else {
            let display = self
                .api
                .query("typeToString", json!({"type":ty["id"],"flags":65}))?;
            let display = display.as_str().context("expected type name")?;
            let display = normalize_type_name(display);
            let preferred = if display.starts_with('{') {
                format!("Type{id}")
            } else {
                display.to_owned()
            };
            let mut preferred = preferred;
            if self.args.unique_names && !ty["symbol"].is_null() {
                let sym = self.property("getSymbolOfType", ty)?;
                if let Some(key) = self.declaration_names.get(&sym["reference"].to_string()) {
                    preferred = key.clone();
                }
            }
            self.name(id, preferred)
        };
        if let Some(custom) = self.args.overrides.as_ref().and_then(|m| m.get(&name)) {
            self.definitions.insert(name.clone(), custom.clone());
            return Ok(reference(&name, self.args.id.as_ref()));
        }

        if self.active.contains(&id) || (!root && self.definitions.contains_key(&name)) {
            self.referenced.insert(id);
            return Ok(reference(&name, self.args.id.as_ref()));
        }
        ensure!(self.active.len() < 160, "excessive type nesting at {name}");
        self.active.insert(id);
        let mut schema = self.body(ty).with_context(|| format!("type {name}"))?;
        self.active.remove(&id);
        let mut named = false;
        if !ty["symbol"].is_null() && (schema["type"] == "object" || schema.get("enum").is_some()) {
            let sym = self.property("getSymbolOfType", ty)?;
            named = flags(&sym) & (32 | 64 | 128 | 256) != 0;
            if named && !root {
                self.annotate(&sym, &mut schema)?;
            }
        }
        let named_ref = self.args.refs
            && schema.get("patternProperties").is_none()
            && (named
                || f & 32768 != 0
                || (!ty["aliasSymbol"].is_null() && f & (UNION | INTERSECTION) != 0));
        if self.referenced.contains(&id) || (named_ref && !root) {
            if self.args.titles {
                schema["title"] = json!(name);
            }
            self.definitions.insert(name.clone(), schema.clone());
            if !root {
                return Ok(reference(&name, self.args.id.as_ref()));
            }
        }
        Ok(schema)
    }

    fn body(&mut self, ty: &Value) -> Result<Value> {
        let f = flags(ty);
        if !ty["symbol"].is_null() && f & (32768 | 65536 | UNION) != 0 {
            let sym = self.property("getSymbolOfType", ty)?;
            if flags(&sym) & (128 | 256) != 0 {
                return self.enumeration(&sym);
            }
        }
        for (mask, kind) in [
            (STR_LITERAL, "string"),
            (NUM_LITERAL, "number"),
            (BOOL_LITERAL, "boolean"),
        ] {
            if f & mask != 0 {
                let value = if mask == BOOL_LITERAL {
                    json!(ty["intrinsicName"] == "true" || ty["value"] == true)
                } else {
                    ty["value"].clone()
                };
                return Ok(if self.args.const_as_enum {
                    json!({"type":kind,"enum":[value]})
                } else {
                    json!({"type":kind,"const":value})
                });
            }
        }
        for (mask, kind) in [
            (STRING, "string"),
            (NUMBER, self.args.number.as_str()),
            (BOOL, "boolean"),
            (8, "null"),
        ] {
            if f & mask != 0 {
                return Ok(json!({"type":kind}));
            }
        }
        if f & 3 != 0 {
            return Ok(json!({}));
        }
        if f & UNION != 0 {
            let members = self.property("getTypesOfType", ty)?;
            // TS5 interns declared types as it visits their declarations. The
            // native checker may allocate them in a different order. Preserve
            // declaration order for named branches, followed by constructed types.
            let mut ordered = Vec::new();
            for member in list(&members)? {
                if flags(member) & (UNDEFINED | NEVER | 16) != 0 {
                    continue;
                }
                let mut order = None;
                if !member["symbol"].is_null() {
                    let sym = self.property("getSymbolOfType", member)?;
                    if self
                        .declaration_names
                        .contains_key(&sym["reference"].to_string())
                    {
                        if let Some(handle) = sym["declarations"][0].as_str() {
                            let mut fields = handle.splitn(3, '.');
                            let index = fields.next().and_then(|n| n.parse::<usize>().ok());
                            fields.next();
                            order = fields.next().zip(index).map(|(f, i)| (f.to_owned(), i));
                        }
                    }
                }
                ordered.push((order, member));
            }
            ordered.sort_by(|(a, _), (b, _)| match (a, b) {
                (Some(a), Some(b)) => a.cmp(b),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                _ => std::cmp::Ordering::Equal,
            });
            let mut branches = Vec::new();
            for (_, member) in ordered {
                branches.push(self.convert(member, false)?);
            }
            return union(branches);
        }
        if f & 65536 != 0 && !ty["symbol"].is_null() {
            let sym = self.property("getSymbolOfType", ty)?;
            if let Some(value) = self.api.member(&sym)?.initializer {
                return Ok(
                    json!({"type":if value.is_string(){"string"}else if value.is_boolean(){"boolean"}else{"number"},"const":value}),
                );
            }
        }
        if f == NEVER {
            bail!("Unsupported type: never")
        }
        if f == UNDEFINED {
            bail!("Not supported: root type undefined")
        }
        if f == 131072 {
            return Ok(json!({"type":"object","properties":{},"additionalProperties":true}));
        }
        if f == 512 {
            return Ok(json!({"type":"object"}));
        }
        if f & TEMPLATE != 0 {
            return self.template(ty);
        }
        if f & (OBJECT | INTERSECTION) != 0 {
            return self.object(ty);
        }
        bail!(
            "unsupported TypeScript type {}",
            self.query("typeToString", ty)?
        )
    }

    fn enumeration(&mut self, sym: &Value) -> Result<Value> {
        let members = self.symbol_query("getExportsOfModule", sym)?;
        let mut entries: Vec<_> = list(&members)?
            .iter()
            .filter(|s| flags(s) & 8 != 0)
            .collect();
        entries.sort_by_key(|s| {
            s["valueDeclaration"]
                .as_str()
                .and_then(|d| d.split('.').next()?.parse::<usize>().ok())
        });
        let mut values = Vec::new();
        let mut kinds = Vec::new();
        for member in entries {
            let result = self.api.query(
                "getConstantValue",
                json!({"location":member["valueDeclaration"]}),
            )?;
            let value = if !result["value"].is_null() {
                result["value"].clone()
            } else if let Some(v) = self.api.member(member)?.initializer {
                v
            } else {
                continue;
            };
            let kind = json_kind(&value);
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
            values.push(value);
        }
        let mut schema = json!({});
        if !kinds.is_empty() {
            schema["type"] = if kinds.len() == 1 {
                json!(kinds[0])
            } else {
                json!(kinds)
            };
        }
        if values.len() == 1 && !self.args.const_as_enum {
            schema["const"] = values.remove(0);
        } else if !values.is_empty() {
            schema["enum"] = json!(values);
        }
        Ok(schema)
    }
    fn template(&mut self, ty: &Value) -> Result<Value> {
        let parts = self.property("getTypesOfType", ty)?;
        let texts = list(&ty["texts"])?;
        let parts = list(&parts)?;
        ensure!(texts.len() == parts.len() + 1, "invalid template literal");
        let mut pattern = String::from("^");
        for (index, text) in texts.iter().enumerate() {
            for c in text.as_str().context("invalid template text")?.chars() {
                if r"\.^$|()[]{}*+?".contains(c) {
                    pattern.push('\\')
                }
                pattern.push(c);
            }
            if let Some(part) = parts.get(index) {
                pattern.push_str(match flags(part) {
                    STRING => ".*",
                    NUMBER | 128 => "[0-9]*",
                    _ => bail!("unsupported template placeholder {part}"),
                });
            }
        }
        pattern.push('$');
        Ok(json!({"type":"string","pattern":pattern}))
    }

    fn object(&mut self, ty: &Value) -> Result<Value> {
        if ty["isTupleType"] == true {
            return self.tuple(ty);
        }
        if self.query("isArrayType", ty)? == true {
            let args = self.query("getTypeArguments", ty)?;
            return Ok(json!({"type":"array","items":self.convert(&args[0],false)?}));
        }
        if flags(ty) & INTERSECTION != 0 {
            let parts = self.property("getTypesOfType", ty)?;
            ensure!(
                list(&parts)?.iter().all(|t| flags(t) & OBJECT != 0),
                "unsupported non-object intersection"
            );
        }
        if !ty["symbol"].is_null() {
            let sym = self.property("getSymbolOfType", ty)?;
            if sym["name"] == "globalThis" {
                return Ok(json!({"type":"object"}));
            }
            if sym["name"] == "Function" && self.args.type_of {
                return Ok(json!({"typeof":"function"}));
            }
            if sym["name"] == "Date"
                && list(&sym["declarations"])?
                    .iter()
                    .any(|d| d.as_str().is_some_and(|s| s.ends_with("/lib.es5.d.ts")))
            {
                ensure!(
                    !self.args.reject_date,
                    "Date is disabled by --rejectDateType"
                );
                return Ok(json!({"type":"string","format":"date-time"}));
            }
        }
        let signatures = self
            .api
            .query("getSignaturesOfType", json!({"type":ty["id"],"kind":0}))?;
        if self.args.type_of && !list(&signatures)?.is_empty() {
            return Ok(json!({"typeof":"function"}));
        }
        ensure!(
            list(&signatures)?.is_empty(),
            "function types cannot be represented in JSON"
        );
        let props = self.query("getPropertiesOfType", ty)?;
        if list(&props)?.is_empty() && self.query("typeToString", ty)? == "{}" {
            return Ok(json!({"type":"object","properties":{}}));
        }

        let mut properties = Map::new();
        let mut required = Vec::new();
        let mut order = Vec::new();
        for symbol in list(&props)? {
            let raw = symbol["name"].as_str().context("missing property name")?;
            let name = if raw.starts_with("___") {
                &raw[1..]
            } else {
                raw
            };
            if flags(symbol) & 8192 != 0 || name.starts_with("__@") {
                continue;
            }
            let mut annotations = json!({});
            self.annotate(symbol, &mut annotations)?;
            if annotations.get("ignore").is_some() {
                continue;
            }
            let member = self.api.member(symbol)?;
            if self.args.exclude_private && member.private {
                continue;
            }
            let t = self.symbol_query("getTypeOfSymbol", symbol)?;
            if flags(&t) & (NEVER | UNDEFINED) != 0 {
                continue;
            }
            let mut value = if annotations.get("type").is_some() {
                json!({})
            } else {
                self.member_schema(&t, symbol, member.type_position)
                    .with_context(|| format!("property {name}"))?
            };
            if member.integer && value["type"] == "number" {
                value["type"] = json!("integer");
            }
            if let Some(meta) = annotations.as_object() {
                apply_annotations(&mut value, meta.clone())?;
            }
            if let Some(default) = member.initializer {
                value["default"] = default;
            }
            if annotations.get("nullable").is_some() {
                make_nullable(&mut value);
                value.as_object_mut().unwrap().remove("nullable");
            }
            if self.args.titles {
                value["title"] = json!(name);
            }
            order.push(name);
            properties.insert(name.to_owned(), value);
            if self.args.required && flags(symbol) & OPTIONAL == 0 {
                let undefined = if flags(&t) & UNION != 0 {
                    list(&self.property("getTypesOfType", &t)?)?
                        .iter()
                        .any(|x| flags(x) & (UNDEFINED | 16) != 0)
                } else {
                    false
                };
                if !undefined {
                    required.push(name)
                }
            }
        }
        let mut schema = json!({"type":"object"});
        if self.args.property_order {
            schema["propertyOrder"] = json!(order);
        }
        if self.args.default_props {
            schema["defaultProperties"] = json!([]);
        }
        if !properties.is_empty() {
            schema["properties"] = json!(properties)
        }
        if !required.is_empty() {
            required.sort();
            schema["required"] = json!(required)
        }
        if self.args.closed {
            schema["additionalProperties"] = json!(false)
        }
        let indexes = self.query("getIndexInfosOfType", ty)?;
        for index in list(&indexes)? {
            let value = self.convert(&index["valueType"], false)?;
            match flags(&index["keyType"]) {
                STRING => schema["additionalProperties"] = value,
                NUMBER => schema["patternProperties"]["^[0-9]+$"] = value,
                _ => bail!(
                    "unsupported index signature key {}",
                    self.query("typeToString", &index["keyType"])?
                ),
            }
        }
        Ok(schema)
    }

    fn member_schema(
        &mut self,
        ty: &Value,
        member: &Value,
        position: Option<usize>,
    ) -> Result<Value> {
        let Some(position) = position else {
            return self.convert(ty, false);
        };
        let file = member["reference"]["file"]["fileName"]
            .as_str()
            .or_else(|| member["declarations"][0].as_str()?.splitn(3, '.').nth(2));
        let mut sym = self.api.query(
            "getSymbolAtPosition",
            json!({"file":file,"position":position}),
        )?;
        if flags(&sym) & 2097152 != 0 {
            sym = self.symbol_query("getAliasedSymbol", &sym)?;
        }
        if sym.is_null() {
            return self.convert(ty, false);
        }
        let name = self
            .declaration_names
            .get(&sym["reference"].to_string())
            .cloned()
            .unwrap_or_else(|| sym["name"].as_str().unwrap_or("").to_owned());
        if let Some(custom) = self.args.overrides.as_ref().and_then(|m| m.get(&name)) {
            self.definitions.insert(name.clone(), custom.clone());
            return Ok(reference(&name, self.args.id.as_ref()));
        }
        if flags(&sym) & 524288 == 0 {
            return self.convert(ty, false);
        }
        let mut annotations = json!({});
        let local = self
            .declaration_names
            .contains_key(&sym["reference"].to_string());
        if local {
            self.annotate(&sym, &mut annotations)?;
        }
        let nullable = annotations
            .as_object_mut()
            .unwrap()
            .remove("nullable")
            .is_some();
        let mut value = self.convert(ty, false)?;
        if self.args.refs && self.args.alias_refs {
            let mut key = name.clone();
            let id = ty["id"].as_u64().unwrap_or_default();
            let mut i = 0;
            while self.owners.get(&key).is_some_and(|owner| *owner != id) {
                i += 1;
                key = format!("{name}_{i}");
            }
            self.owners.insert(key.clone(), id);
            let alias_ref = reference(&key, self.args.id.as_ref());
            if value != alias_ref {
                if !local && ty["objectFlags"].as_u64().unwrap_or(0) & 32 != 0 {
                    let base = if i == 0 {
                        "__type".to_owned()
                    } else {
                        format!("__type_{i}")
                    };
                    self.definitions.insert(base.clone(), value);
                    value = reference(&base, self.args.id.as_ref());
                } else if value.get("$ref").is_some() && !ty["symbol"].is_null() {
                    let base = self.property("getSymbolOfType", ty)?;
                    self.annotate(&base, &mut value)?;
                } else if let Some(meta) = annotations.as_object() {
                    apply_annotations(&mut value, meta.clone())?;
                }
                self.definitions.insert(key, value);
            }
            value = alias_ref;
        } else if value.get("$ref").is_none() {
            if let Some(meta) = annotations.as_object() {
                apply_annotations(&mut value, meta.clone())?;
            }
        }
        if nullable {
            make_nullable(&mut value);
        }
        Ok(value)
    }

    fn tuple(&mut self, ty: &Value) -> Result<Value> {
        let target = self.property("getTargetOfType", ty)?;
        let elements = list(&target["elementFlags"])?;
        let args = self.query("getTypeArguments", ty)?;
        ensure!(
            elements.len() == list(&args)?.len(),
            "incomplete tuple metadata"
        );
        let mut items = vec![];
        let mut rest = None;
        let mut min = 0;
        for (i, (flag, t)) in elements.iter().zip(list(&args)?).enumerate() {
            let mut schema = self.convert(t, false)?;
            if let Some(handle) = target["labeledElementDeclarations"][i].as_str() {
                let mut parts = handle.splitn(3, '.');
                let idx: usize = parts.next().context("tuple label")?.parse()?;
                parts.next();
                let file = parts.next().context("tuple label file")?;
                if let Some(name) = self.api.source(file)?.node_name(idx, 1) {
                    schema["title"] = json!(name);
                }
            }
            match flag.as_u64() {
                Some(1) => {
                    min += 1;
                    items.push(schema)
                }
                Some(2) => items.push(schema),
                Some(4) if i + 1 == elements.len() => rest = Some(schema),
                _ => bail!("unsupported variadic tuple position"),
            }
        }
        let mut schema = json!({"type":"array","minItems":min});
        if rest.is_none() {
            schema["maxItems"] = json!(items.len())
        }
        if items.is_empty() {
            if let Some(r) = rest {
                schema["items"] = r
            }
        } else {
            schema["items"] = json!(items);
            if let Some(r) = rest {
                schema["additionalItems"] = r
            }
        }
        Ok(schema)
    }

    fn require_value(&self, sym: &Value, text: &str) -> Result<Value> {
        static REQUIRE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(r#"^require\((?:'(@?[a-zA-Z0-9./_-]+)'|"(@?[a-zA-Z0-9./_-]+)")\)(?:\.([a-zA-Z0-9_$]+))?(?:\s|$)"#).unwrap()
        });
        let m = REQUIRE
            .captures(text)
            .context("invalid require annotation")?;
        let source = sym["reference"]["file"]["fileName"]
            .as_str()
            .context("missing annotation source")?;
        let output = std::process::Command::new("node")
            .args([
                "-e",
                include_str!("../bindings/require-value.cjs"),
                source,
                m.get(1).or_else(|| m.get(2)).unwrap().as_str(),
                m.get(3).map_or("", |s| s.as_str()),
                if self.args.ts_node { "true" } else { "false" },
            ])
            .output()?;
        ensure!(
            output.status.success(),
            "loading annotation: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    }
    fn annotate(&mut self, sym: &Value, schema: &mut Value) -> Result<()> {
        let mut doc = self.symbol_query("getDocumentationComment", sym)?;
        if let (Some(text), Some(handle)) = (doc.as_str(), sym["declarations"][0].as_str()) {
            if !text.is_empty() {
                let mut parts = handle.splitn(3, '.');
                let index: usize = parts.next().context("declaration index")?.parse()?;
                parts.next();
                if let Some(file) = parts.next() {
                    doc = json!(self.api.source(file)?.restore_links(index, text.to_owned()));
                }
            }
        }
        let tags = self.symbol_query("getJsDocTags", sym)?;
        let mut meta = Map::new();
        if doc.as_str().is_some_and(|s| !s.is_empty()) {
            meta.insert("description".into(), doc);
        }
        for tag in list(&tags)? {
            let name = tag["name"]
                .as_str()
                .unwrap_or("")
                .trim_start_matches("TJS-");
            let text = tag["text"].as_str().unwrap_or("").trim();
            let (name, text) = if name == "items" && text.starts_with('.') {
                let (key, value) = text
                    .split_once(char::is_whitespace)
                    .unwrap_or((text, "true"));
                (format!("items{key}"), value.trim())
            } else {
                (name.to_owned(), text)
            };
            let name = name.as_str();
            let keyword_supports_value =
                matches!(
                    name,
                    "examples"
                        | "default"
                        | "enum"
                        | "minimum"
                        | "maximum"
                        | "exclusiveMinimum"
                        | "exclusiveMaximum"
                        | "multipleOf"
                        | "minLength"
                        | "maxLength"
                        | "minItems"
                        | "maxItems"
                        | "minProperties"
                        | "maxProperties"
                        | "uniqueItems"
                        | "additionalProperties"
                        | "items"
                        | "required"
                        | "oneOf"
                        | "anyOf"
                        | "allOf"
                        | "propertyNames"
                        | "type"
                        | "title"
                        | "pattern"
                        | "format"
                        | "$ref"
                        | "$id"
                        | "$comment"
                ) || self.args.validation_keywords.iter().any(|key| key == name);
            if keyword_supports_value && text.starts_with("require(") {
                let value = self.require_value(sym, text)?;
                ensure!(
                    name != "examples" || value.is_array(),
                    "@examples expects an array"
                );
                meta.insert(name.to_owned(), value);
                continue;
            }
            match name {
                "nullable" => {
                    meta.insert(name.into(), json!(true));
                }
                "enum" if text.starts_with('{') => continue,
                "ignore" => {
                    meta.insert(name.into(), json!(true));
                }
                "$comment" | "$ref" | "$id" | "description" | "title" | "pattern" | "format"
                | "type" => {
                    meta.insert(name.to_owned(), json!(text));
                }
                "minimum"
                | "maximum"
                | "exclusiveMinimum"
                | "exclusiveMaximum"
                | "multipleOf"
                | "minLength"
                | "maxLength"
                | "minItems"
                | "maxItems"
                | "minProperties"
                | "maxProperties"
                | "uniqueItems"
                | "examples"
                | "enum"
                | "additionalProperties" => {
                    meta.insert(
                        name.to_owned(),
                        serde_json::from_str(text)
                            .with_context(|| format!("invalid @{name} value {text}"))?,
                    );
                }
                "items" | "required" | "oneOf" | "anyOf" | "allOf" | "propertyNames" => {
                    meta.insert(
                        name.into(),
                        serde_json::from_str(text).with_context(|| format!("invalid @{name}"))?,
                    );
                }
                key if key.starts_with("items.") => {
                    let items = meta.entry("items").or_insert_with(|| json!({}));
                    items[&key[6..]] = serde_json::from_str(text).unwrap_or_else(|_| json!(text));
                }
                "default" => {
                    meta.insert(
                        name.into(),
                        serde_json::from_str(text).unwrap_or_else(|_| json!(text)),
                    );
                }
                keyword if self.args.validation_keywords.iter().any(|k| k == keyword) => {
                    meta.insert(
                        keyword.into(),
                        if text.is_empty()
                            && tag["name"].as_str().is_some_and(|n| n.starts_with("TJS-"))
                        {
                            json!(true)
                        } else {
                            serde_json::from_str(text).unwrap_or_else(|_| json!(text))
                        },
                    );
                }
                _ => {}
            }
        }
        apply_annotations(schema, meta)
    }
}

fn apply_annotations(schema: &mut Value, mut meta: Map<String, Value>) -> Result<()> {
    if schema.get("$ref").is_some() {
        meta.retain(|k, _| {
            matches!(
                k.as_str(),
                "default" | "description" | "examples" | "title" | "$ref"
            )
        });
    }
    if meta.contains_key("type") {
        *schema = json!({});
    }
    if schema["additionalProperties"].is_object() {
        meta.remove("additionalProperties");
    }
    schema
        .as_object_mut()
        .context("invalid schema")?
        .extend(meta);
    Ok(())
}

fn union(branches: Vec<Value>) -> Result<Value> {
    ensure!(!branches.is_empty(), "union contains no JSON values");
    let mut complex = Vec::new();
    let mut simple = Vec::new();
    let mut literals = Vec::new();
    for branch in branches {
        if let Some(value) = branch.get("const") {
            if !literals.contains(value) {
                literals.push(value.clone());
            }
        } else if branch.as_object().is_some_and(|m| m.len() == 1) && branch["type"].is_string() {
            if !simple.contains(&branch["type"]) {
                simple.push(branch["type"].clone());
            }
        } else {
            complex.push(branch);
        }
    }
    if literals.len() == 2 && literals.iter().all(Value::is_boolean) {
        simple.push(json!("boolean"));
    } else if !literals.is_empty() {
        literals.sort_by_cached_key(|v| {
            v.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| v.to_string())
        });
        let mut literal = if literals.len() == 1 {
            json!({"const":literals[0]})
        } else {
            json!({"enum":literals})
        };
        if let Some(kind) = ["string", "number", "boolean"]
            .into_iter()
            .find(|kind| literals.iter().all(|v| json_kind(v) == *kind))
        {
            literal["type"] = json!(kind);
        }
        complex.push(literal);
    }
    // Intrinsic types are ordered by the checker IDs in TypeScript 5.
    simple.sort_by_key(|v| {
        ["null", "string", "number", "boolean"]
            .iter()
            .position(|k| v == k)
            .unwrap_or(5)
    });
    if !simple.is_empty() {
        complex.push(json!({"type":if simple.len()==1{simple.remove(0)}else{json!(simple)}}));
    }
    Ok(if complex.len() == 1 {
        complex.remove(0)
    } else {
        json!({"anyOf":complex})
    })
}
fn json_kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Number(_) => "number",
        Value::Bool(_) => "boolean",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn normalize_type_name(name: &str) -> String {
    static FILE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(?:import\("[^"]*"\)|"[^"]*")\.| "#).unwrap()
    });
    FILE.replace_all(name, "").into_owned()
}

fn make_nullable(schema: &mut Value) {
    if schema.as_object().is_some_and(|m| m.len() == 1) && schema["type"].is_string() {
        schema["type"] = json!([schema["type"], "null"]);
    } else if let Some(union) = schema.get_mut("anyOf").and_then(Value::as_array_mut) {
        union.push(json!({"type":"null"}));
    } else {
        *schema = json!({"anyOf":[schema.take(),{"type":"null"}]});
    }
}
