//! Local HTTP server for the pad UI. The simulator binary and the Tauri shell
//! both serve the same UI and API, so the frontend is identical everywhere.

use crate::actions;
use crate::config::{Config, ConfigStore};
use crate::engine::{Engine, PointerInput};
use crate::shapes::Point;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server};

pub struct App {
    pub store: ConfigStore,
    pub engine: Engine,
    pub config_rev: u64,
}

pub type Shared = Arc<Mutex<App>>;

const INDEX_HTML: &str = include_str!("web/index.html");
const APP_JS: &str = include_str!("web/app.js");
const STYLES_CSS: &str = include_str!("web/styles.css");

/// Label of the key that opens the layer, shown in the UI.
/// Windows and Linux use Alt, macOS uses Command.
pub fn modifier_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Alt"
    }
}

impl App {
    /// Full state for the UI: alt layer, active zone, live preview, values and messages.
    pub fn snapshot(&mut self) -> Value {
        let st = self.engine.adapter.state();
        json!({
            "alt": self.engine.alt,
            "platform": std::env::consts::OS,
            "modifier": modifier_label(),
            "zone": self.engine.active_zone,
            "pointerSeq": self.engine.pointer_seq(),
            "preview": self.engine.preview,
            "stroke": self.engine.stroke,
            "track": st,
            "message": { "text": self.engine.message, "seq": self.engine.message_seq },
            "lastShape": self.engine.last_shape,
            "lastAction": { "text": self.engine.last_action, "seq": self.engine.last_action_seq },
            "simulated": self.engine.adapter.simulated(),
            "adapter": self.engine.adapter.name(),
            "configRev": self.config_rev,
            "configPath": self.store.save_path().display().to_string()
        })
    }

    fn config_payload(&self) -> Value {
        json!({
            "config": self.store.config(),
            "catalogue": actions::catalogue(),
            "zones": crate::zones::ZONE_ORDER,
            "templates": crate::shapes::TEMPLATE_NAMES,
            "configRev": self.config_rev,
            "configPath": self.store.save_path().display().to_string()
        })
    }

    fn apply_config(&mut self, next: Config) -> Result<Value, String> {
        let saved = self.store.save(next)?;
        self.engine.set_config(saved);
        self.config_rev += 1;
        let mut payload = self.config_payload();
        payload["saved"] = json!(true);
        payload["config"] = serde_json::to_value(self.store.config()).map_err(|e| e.to_string())?;
        payload["configRev"] = json!(self.config_rev);
        Ok(payload)
    }
}

fn respond(req: Request, status: u16, content_type: &str, body: String) {
    let ct = Header::from_bytes(&b"Content-Type"[..], content_type.as_bytes()).unwrap();
    let cc = Header::from_bytes(&b"Cache-Control"[..], &b"no-store"[..]).unwrap();
    let _ = req.respond(
        Response::from_string(body)
            .with_status_code(status)
            .with_header(ct)
            .with_header(cc),
    );
}

fn ok_json(req: Request, value: Value) {
    respond(req, 200, "application/json; charset=utf-8", value.to_string());
}

fn err_json(req: Request, status: u16, message: &str) {
    respond(req, status, "application/json; charset=utf-8", json!({ "error": message }).to_string());
}

fn parse_points(value: &Value) -> Vec<Point> {
    let mut out = Vec::new();
    if let Some(arr) = value.get("points").and_then(|v| v.as_array()) {
        for item in arr {
            let pt = if let Some(a) = item.as_array() {
                match (a.first().and_then(|x| x.as_f64()), a.get(1).and_then(|y| y.as_f64())) {
                    (Some(x), Some(y)) => Some(Point { x, y }),
                    _ => None,
                }
            } else {
                match (item.get("x").and_then(|x| x.as_f64()), item.get("y").and_then(|y| y.as_f64())) {
                    (Some(x), Some(y)) => Some(Point { x, y }),
                    _ => None,
                }
            };
            if let Some(p) = pt {
                out.push(p);
            }
        }
    }
    out
}

fn handle(app: &Shared, mut req: Request) {
    let method = req.method().clone();
    let url = req.url().split('?').next().unwrap_or("/").to_string();
    let mut body = String::new();
    if method == Method::Post || method == Method::Put {
        let _ = req.as_reader().read_to_string(&mut body);
    }

    match (method, url.as_str()) {
        (Method::Get, "/") | (Method::Get, "/index.html") => {
            respond(req, 200, "text/html; charset=utf-8", INDEX_HTML.to_string());
        }
        (Method::Get, "/app.js") => respond(req, 200, "text/javascript; charset=utf-8", APP_JS.to_string()),
        (Method::Get, "/styles.css") => respond(req, 200, "text/css; charset=utf-8", STYLES_CSS.to_string()),
        (Method::Get, "/favicon.ico") => respond(req, 204, "image/x-icon", String::new()),

        (Method::Get, "/api/state") => {
            let mut a = app.lock().unwrap();
            ok_json(req, a.snapshot());
        }
        (Method::Post, "/api/alt") => {
            let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let down = parsed.get("down").and_then(|v| v.as_bool()).unwrap_or(false);
            let mut a = app.lock().unwrap();
            a.engine.set_alt(down);
            ok_json(req, a.snapshot());
        }
        (Method::Post, "/api/pointer") => {
            match serde_json::from_str::<PointerInput>(&body) {
                Ok(input) => {
                    let mut a = app.lock().unwrap();
                    a.engine.pointer(&input);
                    let snap = a.snapshot();
                    ok_json(req, snap);
                }
                Err(e) => err_json(req, 400, &format!("bad pointer input: {e}")),
            }
        }
        (Method::Post, "/api/action") => {
            let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let action = parsed.get("action").and_then(|v| v.as_str()).unwrap_or("");
            let param = parsed.get("param").and_then(|v| v.as_str()).unwrap_or("");
            let amount = parsed.get("amount").and_then(|v| v.as_f64());
            if !actions::is_action(action) {
                err_json(req, 400, "unknown action");
                return;
            }
            let mut a = app.lock().unwrap();
            match amount {
                Some(v) => a.engine.run_amount(action, v),
                None => a.engine.run_action(action, param),
            };
            let snap = a.snapshot();
            ok_json(req, snap);
        }
        (Method::Post, "/api/shapes/recognise") => {
            let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let pts = parse_points(&parsed);
            let a = app.lock().unwrap();
            let m = a.engine.match_shape(&pts);
            let result = match m {
                Some((idx, name, distance)) => {
                    let binding = &a.engine.config.shapes[idx];
                    json!({ "match": { "shapeId": binding.id, "name": name, "action": binding.action, "distance": distance } })
                }
                None => json!({ "match": Value::Null }),
            };
            ok_json(req, result);
        }
        (Method::Get, "/api/config") => {
            let a = app.lock().unwrap();
            ok_json(req, a.config_payload());
        }
        (Method::Put, "/api/config") => {
            match serde_json::from_str::<Config>(&body) {
                Ok(cfg) => {
                    let mut a = app.lock().unwrap();
                    match a.apply_config(cfg) {
                        Ok(payload) => ok_json(req, payload),
                        Err(e) => err_json(req, 400, &e),
                    }
                }
                Err(e) => err_json(req, 400, &format!("bad config: {e}")),
            }
        }
        (Method::Post, "/api/reset") => {
            let mut a = app.lock().unwrap();
            let cfg = a.store.reset();
            a.engine.set_config(cfg);
            a.config_rev += 1;
            let payload = a.config_payload();
            ok_json(req, payload);
        }
        _ => err_json(req, 404, "not found"),
    }
}

/// Serve the UI and API forever. Blocks the calling thread.
pub fn serve(app: Shared, port: u16) -> Result<(), String> {
    let server = Server::http(("0.0.0.0", port)).map_err(|e| format!("cannot bind port {port}: {e}"))?;
    // Poll so idle wakeups stay cheap; requests are answered on the same thread.
    for request in server.incoming_requests() {
        handle(&app, request);
        std::thread::sleep(Duration::from_millis(0));
    }
    Ok(())
}

/// Start the server on a background thread. Returns the bound port.
pub fn spawn(app: Shared, port: u16) -> Result<u16, String> {
    // Try the wanted port first, then a free one.
    let bind_port = if Server::http(("0.0.0.0", port)).is_ok() { port } else { 0 };
    let server = Server::http(("0.0.0.0", bind_port)).map_err(|e| format!("cannot bind port: {e}"))?;
    let actual = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(port);
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            handle(&app, request);
        }
    });
    Ok(actual)
}
