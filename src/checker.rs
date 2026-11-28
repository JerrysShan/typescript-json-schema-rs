use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// One tsrs 7.1.0-beta.tsrs5 API session. Type and symbol handles belong to its snapshot.
pub struct Checker {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    seq: u64,
    snapshot: Value,
    project: Value,
    pub files: Vec<Value>,
    pub roots: Vec<Value>,
    sources: std::collections::HashMap<String, crate::source::Source>,
}

impl Drop for Checker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Checker {
    pub fn open(exe: &Path, path: &Path, strict: bool, ignore_errors: bool) -> Result<Self> {
        let paths = if path.is_dir() {
            let config = path.join("tsconfig.json");
            vec![dunce::canonicalize(&config)
                .with_context(|| format!("opening config {}", config.display()))?]
        } else if path.exists() {
            vec![dunce::canonicalize(path)?]
        } else {
            let pattern = path.to_str().context("invalid input path")?;
            let mut files = Vec::new();
            for entry in glob::glob(pattern)? {
                let file = entry?;
                if file.is_file() {
                    files.push(dunce::canonicalize(file)?);
                }
            }
            files
        };
        let path = paths
            .first()
            .with_context(|| format!("no files match {}", path.display()))?;
        let cwd = path.parent().context("expected project or source file")?;
        let mut child = Command::new(exe)
            .args(["--api", "--async", "--cwd"])
            .arg(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .with_context(|| {
                format!(
                    "starting {} (install tsrs@7.1.0-beta.tsrs5 or set TS_RUST_BIN)",
                    exe.display()
                )
            })?;
        let mut api = Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            seq: 0,
            snapshot: Value::Null,
            project: Value::Null,
            roots: vec![],
            files: vec![],
            sources: Default::default(),
        };
        api.call("initialize", Value::Null)?;
        let config = paths.len() == 1 && path.extension().is_some_and(|ext| ext == "json");
        let params = if config {
            // Project inputs use the compiler options resolved from tsconfig.
            json!({"openProjects":[path]})
        } else {
            json!({"createPrograms":[{"rootFiles":paths,"compilerOptions":{"strictNullChecks":strict,"strict":false,"types":[],"target":7}}]})
        };
        let opened = api.call("createSnapshot", params)?;
        let project = opened["projects"]
            .as_array()
            .context("missing projects")?
            .iter()
            .find(|p| {
                !config
                    || p["configFileName"].as_str().is_some_and(|name| {
                        Path::new(name) == path
                            || dunce::canonicalize(name).ok().as_ref() == Some(path)
                    })
            })
            .context("checker could not load project")?;
        api.project = project["id"].clone();
        api.snapshot = opened["snapshot"].clone();
        api.files = list(&project["parsedCommandLine"]["fileNames"])?.to_vec();
        api.roots = api.files.clone();
        if !ignore_errors {
            for method in [
                "getConfigFileParsingDiagnostics",
                "getProgramDiagnostics",
                "getGlobalDiagnostics",
                "getSyntacticDiagnostics",
                "getSemanticDiagnostics",
            ] {
                let issues = api.query(method, json!({}))?;
                // TypeScript 5 accepts internal module declarations and the ES5 target.
                // The native checker still supplies the type graph for both.
                if let Some(error) = list(&issues)?.iter().find(|d| {
                    (d["category"] == 1 || d["category"].is_null())
                        && d["code"] != 1540
                        && !(d["code"] == 5108
                            && d["text"].as_str().unwrap_or("").contains("target=ES5"))
                }) {
                    bail!("TypeScript {method}: {error}");
                }
            }
        }
        // A tsconfig may list just an entry point while its imported declarations
        // live in other local files. Include these when looking up a root symbol.
        let names = api.query("getSourceFileNames", json!({}))?;
        for file in list(&names)? {
            if api.files.contains(file) {
                continue;
            }
            let meta = api.query("getSourceFileMetadata", json!({"file":file}))?;
            if meta["isDefaultLibrary"] == false && meta["isFromExternalLibrary"] == false {
                api.files.push(file.clone());
            }
        }
        Ok(api)
    }

    pub fn member(&mut self, symbol: &Value) -> Result<crate::source::Member> {
        let Some(handle) = symbol["valueDeclaration"]
            .as_str()
            .or_else(|| symbol["declarations"][0].as_str())
        else {
            return Ok(Default::default());
        };
        let mut parts = handle.splitn(3, '.');
        let index = parts.next().context("invalid node handle")?.parse()?;
        let kind = parts.next().context("missing node kind")?.parse()?;
        if !matches!(kind, 174 | 173 | 304 | 307) {
            return Ok(Default::default());
        }
        let file = symbol["reference"]["file"]["fileName"]
            .as_str()
            .or_else(|| parts.next())
            .context("missing source filename")?;
        Ok(self.source(file)?.member(index, kind))
    }

    pub fn source(&mut self, file: &str) -> Result<&crate::source::Source> {
        if !self.sources.contains_key(file) {
            let response = self.query("getSourceFile", json!({"file":file}))?;
            let data = response["data"]
                .as_str()
                .or_else(|| response.as_str())
                .context("missing encoded AST")?;
            self.sources
                .insert(file.to_owned(), crate::source::Source::decode(data)?);
        }
        Ok(&self.sources[file])
    }

    pub fn query(&mut self, method: &str, mut params: Value) -> Result<Value> {
        params["snapshot"] = self.snapshot.clone();
        params["project"] = self.project.clone();
        self.call(method, params)
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.seq += 1;
        let request = json!({"jsonrpc":"2.0","id":self.seq,"method":method,"params":params});
        let bytes = serde_json::to_vec(&request)?;
        write!(self.input, "Content-Length: {}\r\n\r\n", bytes.len())?;
        self.input.write_all(&bytes)?;
        self.input.flush()?;
        loop {
            let mut length = None;
            let mut header = String::new();
            loop {
                header.clear();
                ensure!(
                    self.output.read_line(&mut header)? > 0,
                    "checker closed during {method}"
                );
                if header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") {
                        length = Some(value.trim().parse::<usize>()?);
                    }
                }
            }
            let mut body = vec![0; length.context("missing Content-Length")?];
            self.output.read_exact(&mut body)?;
            let response: Value = serde_json::from_slice(&body)?;
            if response.get("id").is_none() {
                continue;
            }
            ensure!(response["id"] == self.seq, "unexpected checker response");
            if let Some(error) = response.get("error") {
                bail!("{method}: {error}")
            }
            return response
                .get("result")
                .cloned()
                .ok_or_else(|| anyhow!("missing {method} result"));
        }
    }
}

pub fn list(value: &Value) -> Result<&[Value]> {
    if value.is_null() {
        return Ok(&[]);
    }
    Ok(value
        .as_array()
        .context("expected a list from the checker")?)
}
