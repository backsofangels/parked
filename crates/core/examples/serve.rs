//! Runs the interface in a browser, with the real session behind it:
//! `cargo run --example serve -- <dump files>`, then open http://127.0.0.1:4173 (or PORT)

use dump_core::session::Session;
use dump_core::settings::Settings;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};

const BRIDGE: &str = "<script>window.__TAURI__ = {
  core: { invoke: (command, args) => fetch('/invoke/' + command, { method: 'POST', body: JSON.stringify(args ?? {}) }).then(async (r) => { const v = await r.json(); if (!r.ok) throw v; return v }) },
  event: { listen: () => {} },
}</script>";

fn invoke(session: &mut Session, files: &[String], command: &str, args: Value) -> Result<Value, String> {
    let id = args["id"].as_u64().unwrap_or(0) as usize;
    Ok(match command {
        "thread" => json!(session.thread(id, args["index"].as_u64().unwrap_or(0) as usize)),
        "search" => json!(session.search(id, args["query"].as_str().unwrap_or(""))),
        "compare" => json!(session.compare(&serde_json::from_value::<Vec<usize>>(args["ids"].clone()).unwrap_or_default())),
        "flame" => {
            let threads: Option<Vec<usize>> = serde_json::from_value(args["threads"].clone()).map_err(|e| e.to_string())?;
            json!(session.flame(id, threads.as_deref()))
        }
        "export_report" | "pick_folder" => Value::Null,
        _ => {
            if command == "close_dump" {
                session.close(id);
            }
            if command == "save_settings" {
                session.settings = serde_json::from_value::<Settings>(args["settings"].clone()).map_err(|e| e.to_string())?.checked()?;
            }
            let failures = if command == "startup" { session.open(files) } else { vec![] };
            json!({ "settings": &session.settings, "dumps": session.dumps(), "failures": failures })
        }
    })
}

fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
    let ui = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui");
    let mut session = Session::default();
    for stream in std::net::TcpListener::bind("127.0.0.1:" .to_string() + &std::env::var("PORT").unwrap_or("4173".into())).unwrap().incoming() {
        let Ok(mut stream) = stream else { continue };
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut lines = reader.by_ref().lines().map_while(Result::ok).take_while(|l| !l.is_empty());
        let Some(request) = lines.next() else { continue };
        let length = lines.filter_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok()).last().unwrap_or(0);
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            continue;
        }
        let path = request.split(' ').nth(1).unwrap_or("/").split('?').next().unwrap_or("/");
        let (status, kind, content) = if let Some(command) = path.strip_prefix("/invoke/") {
            let args = serde_json::from_slice(&body).unwrap_or_default();
            let (status, value) = match invoke(&mut session, &files, command, args) {
                Ok(value) => ("200 OK", value),
                Err(message) => ("400 Bad Request", json!(message)),
            };
            (status, "application/json", value.to_string().into_bytes())
        } else {
            let file = if path == "/" { "/index.html" } else { path };
            let kind = match file.rsplit('.').next() {
                Some("html") => "text/html",
                Some("js") => "text/javascript",
                Some("css") => "text/css",
                _ => "font/woff2",
            };
            let mut content = if file.contains("..") { vec![] } else { std::fs::read(format!("{ui}{file}")).unwrap_or_default() };
            if kind == "text/html" {
                content = String::from_utf8_lossy(&content).replace("<script", &format!("{BRIDGE}<script")).into_bytes();
            }
            ("200 OK", kind, content)
        };
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n", content.len());
        let _ = stream.write_all(&content);
    }
}
