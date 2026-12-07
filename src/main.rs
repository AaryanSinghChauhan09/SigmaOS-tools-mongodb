//! SigmaOS-tools-mongodb — persistent collection CLI.
//!
//! Store: JSON file {"name":..., "docs":[{"id","fields":{...}}]}
//! resolved via --store, $MONGO_STORE, or ./mongo-store.json.
//!
//! Commands:
//!   insert <store> <id> key=val [key=val ...]
//!   find <store> <key> <value>
//!   delete <store> <id>
//!   count <store>
//!   list <store>

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;
use SigmaOS_tools_mongodb::{MongoCollection, MongoDocument};

#[derive(Serialize, Deserialize)]
struct Store {
    name: String,
    docs: Vec<MongoDocument>,
}

fn load(path: &PathBuf) -> Result<MongoCollection, String> {
    if path.exists() {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let store: Store = serde_json::from_str(&text).map_err(|e| format!("bad store: {e}"))?;
        let mut col = MongoCollection::new(&store.name);
        col.load_documents(store.docs).map_err(|e| e.to_string())?;
        Ok(col)
    } else {
        Ok(MongoCollection::new("collection"))
    }
}

fn save(path: &PathBuf, col: &MongoCollection) -> Result<(), String> {
    let store = Store {
        name: col.name.clone(),
        docs: col.documents().cloned().collect(),
    };
    let json = serde_json::to_string_pretty(&store).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

fn parse_kv(pairs: &[&String]) -> Result<HashMap<String, String>, String> {
    let mut fields = HashMap::new();
    for p in pairs {
        let Some((k, v)) = p.split_once('=') else {
            return Err(format!("bad field (need key=value): {p}"));
        };
        fields.insert(k.to_string(), v.to_string());
    }
    Ok(fields)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: mongodb insert|find|delete|count|list <store> ...");
        return ExitCode::from(2);
    }
    let cmd = args[0].as_str();
    let positional: Vec<&String> = args[1..].iter().collect();
    let Some(store_tok) = positional.first() else {
        eprintln!("usage: mongodb <cmd> <store> ...");
        return ExitCode::from(2);
    };
    let path = if store_tok.as_str() == "-" {
        PathBuf::from(std::env::var("MONGO_STORE").unwrap_or_else(|_| "mongo-store.json".into()))
    } else {
        PathBuf::from(store_tok.as_str())
    };
    let rest: Vec<&String> = positional[1..].to_vec();
    let mut col = match load(&path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut dirty = false;
    match cmd {
        "insert" => {
            let Some((id, fields_args)) = rest.split_first() else {
                eprintln!("usage: mongodb insert <store> <id> key=val...");
                return ExitCode::from(2);
            };
            match parse_kv(fields_args) {
                Ok(fields) => {
                    let doc = MongoDocument {
                        id: (*id).clone(),
                        fields,
                    };
                    match col.insert_one(doc) {
                        Ok(()) => {
                            dirty = true;
                            println!("inserted id={} count={}", id, col.count());
                        }
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::FAILURE;
                        }
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
                }
            }
        }
        "find" => {
            if rest.len() < 2 {
                eprintln!("usage: mongodb find <store> <key> <value>");
                return ExitCode::from(2);
            }
            let docs = col.find(rest[0], rest[1]);
            println!("matches={}", docs.len());
            for d in docs {
                let mut kv: Vec<String> =
                    d.fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
                kv.sort();
                println!("  id={} {}", d.id, kv.join(" "));
            }
        }
        "delete" => {
            let Some(id) = rest.first() else {
                eprintln!("usage: mongodb delete <store> <id>");
                return ExitCode::from(2);
            };
            if col.delete_one(id) {
                dirty = true;
                println!("deleted id={id} count={}", col.count());
            } else {
                println!("not found id={id}");
            }
        }
        "count" => println!("{}", col.count()),
        "list" => {
            let mut docs: Vec<&MongoDocument> = col.documents().collect();
            docs.sort_by(|a, b| a.id.cmp(&b.id));
            for d in docs {
                let mut kv: Vec<String> =
                    d.fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
                kv.sort();
                println!("id={} {}", d.id, kv.join(" "));
            }
        }
        _ => {
            eprintln!("unknown command: {cmd}");
            return ExitCode::from(2);
        }
    }
    if dirty {
        if let Err(e) = save(&path, &col) {
            eprintln!("error saving store: {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
