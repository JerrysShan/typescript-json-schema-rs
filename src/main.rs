use anyhow::{Context, Result};
use clap::Parser;
use std::path::PathBuf;
use typescript_json_schema_rs::{generate_schema, list_symbols, Settings};

/// Generate Draft-07 JSON Schema from TypeScript using tsrs.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// tsconfig.json, a TypeScript file, or a quoted file glob
    input: PathBuf,
    /// Declaration name, qualified namespace name, or '*'
    symbol: String,
    #[arg(long)]
    list_symbols: bool,
    #[command(flatten)]
    settings: Settings,
    /// Output file (default stdout)
    #[arg(short, long)]
    out: Option<PathBuf>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let schema = if cli.list_symbols {
        list_symbols(cli.input, &cli.settings)?
    } else {
        generate_schema(cli.input, &cli.symbol, &cli.settings)?
    };
    let output = serde_json::to_string_pretty(&schema)? + "\n";
    if let Some(path) = cli.out {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        std::fs::write(&path, output).with_context(|| format!("writing {}", path.display()))?;
    } else {
        print!("{output}");
    }
    Ok(())
}
