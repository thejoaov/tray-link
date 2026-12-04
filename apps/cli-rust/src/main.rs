#![forbid(unsafe_code)]

use chrono::{SecondsFormat, Utc};
use clap::{Parser, Subcommand};
use path_clean::PathClean;
use serde_json::{Map, Value, json};
use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tray_core::storage::Store;
use uuid::Uuid;

mod config;
mod list;
mod migrate;
mod open;

const TOOL_CATALOG: &str =
    include_str!("../../../packages/tray-shared/src/constants/supported-tool-catalog.json");

#[derive(Parser)]
#[command(
    name = "tlink",
    version,
    about = "CLI to manage your Tray Link projects"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Add a new project to Tray Link
    Add {
        path: PathBuf,
        #[arg(short, long)]
        name: Option<String>,
    },
    /// Remove a project by name or ID
    Remove { target: String },
    /// List all projects registered in Tray Link
    List,
    /// Open a project in the configured editor and/or terminal
    Open(open::OpenArgs),
    /// Manage Tray Link configuration
    Config(config::ConfigArgs),
    /// Migrate projects from legacy vs-tray / Tray Link into the current config
    Migrate {
        #[arg(long)]
        dry_run: bool,
        #[arg(short, long)]
        force: bool,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(message) => {
            if !message.is_empty() {
                println!("{message}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<String, String> {
    let directory = match env::var_os("TRAY_LINK_PREVIEW_CONFIG_DIR") {
        Some(path) if Path::new(&path).is_absolute() => PathBuf::from(path),
        Some(_) => return Err("TRAY_LINK_PREVIEW_CONFIG_DIR must be absolute".into()),
        None => dirs::config_dir()
            .ok_or("Could not find the Tray Link config directory")?
            .join("com.traylink.rust-preview"),
    };
    let store = Store::new(directory.join("config.json"));
    match cli.command {
        Command::Add { path, name } => add(&store, path, name),
        Command::Remove { target } => remove(&store, &target),
        Command::List => list::list_projects(&store),
        Command::Open(args) => {
            open::open_project(&store, args)?;
            Ok(String::new())
        }
        Command::Config(args) => config::run(&store, args),
        Command::Migrate { dry_run, force: _ } => migrate::run(&store, dry_run),
    }
}

fn projects(data: &mut Map<String, Value>) -> &mut Vec<Value> {
    let value = data.entry("projects").or_insert(Value::Array(vec![]));
    if !value.is_array() {
        *value = Value::Array(vec![]);
    }
    value.as_array_mut().expect("projects array")
}

fn add(store: &Store, path: PathBuf, name: Option<String>) -> Result<String, String> {
    let full_path = std::path::absolute(&path)
        .map_err(|error| error.to_string())?
        .clean();
    if !full_path.exists() {
        return Err(format!(
            "Error: Path {} does not exist",
            full_path.display()
        ));
    }
    let name = name.filter(|name| !name.is_empty()).unwrap_or_else(|| {
        full_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    let now = Utc::now();
    let timestamp = now.to_rfc3339_opts(SecondsFormat::Millis, true);
    store.update(|data| {
        projects(data).push(json!({
            "id": Uuid::new_v4().to_string(),
            "name": name,
            "path": full_path,
            "createdAt": timestamp,
            "updatedAt": timestamp,
            "position": now.timestamp_millis(),
            "isFavorite": false,
            "defaultEditor": null,
            "defaultTerminal": null,
            "source": "cli"
        }));
    })?;
    Ok(format!("Added project: {name} ({})", full_path.display()))
}

fn remove(store: &Store, target: &str) -> Result<String, String> {
    let removed_name = store.edit(|data| {
        let projects = projects(data);
        let Some(project) = projects.iter().find(|project| {
            project["id"].as_str() == Some(target) || project["name"].as_str() == Some(target)
        }) else {
            return Err(format!("Project not found: {target}"));
        };
        let id = project["id"].clone();
        let removed_name = project["name"].as_str().unwrap_or("undefined").to_owned();
        projects.retain(|project| project["id"] != id);
        Ok(removed_name)
    })?;
    Ok(format!("Removed project: {removed_name}"))
}
