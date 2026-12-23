use mysql::prelude::*;
use redis::Commands;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

static SLEEPERS: OnceLock<Mutex<HashMap<u16, tokio::sync::watch::Sender<bool>>>> = OnceLock::new();
static DB_POOL: OnceLock<Option<mysql::Pool>> = OnceLock::new();
static REDIS_CLIENT: OnceLock<Option<redis::Client>> = OnceLock::new();

fn db_pool() -> Option<&'static mysql::Pool> {
    DB_POOL.get_or_init(|| {
        let url = std::env::var("ZELRIA_MYSQL_URL")
            .unwrap_or_else(|_| "mysql://zelria:ZelriaDb2026!@127.0.0.1:3306/zelria".to_string());
        mysql::Pool::new(url.as_str()).ok()
    }).as_ref()
}

fn redis_client() -> Option<&'static redis::Client> {
    REDIS_CLIENT.get_or_init(|| {
        let url = std::env::var("ZELRIA_REDIS_URL")
            .unwrap_or_else(|_| "redis://127.0.0.1:6379/".to_string());
        redis::Client::open(url).ok()
    }).as_ref()
}

fn sleepers_map() -> &'static Mutex<HashMap<u16, tokio::sync::watch::Sender<bool>>> {
    SLEEPERS.get_or_init(|| Mutex::new(HashMap::new()))
}

const PANEL_HTML: &str = include_str!("../../panel/index.html");
const LP_HTML: &str = include_str!("../../panel/lp.html");
const LOGIN_HTML: &str = include_str!("../../panel/login.html");
const CONFIG_PATH: &str = "zelria.toml";
const CONTROL_ADDR: &str = "127.0.0.1:25580";

#[tokio::main]
async fn main() {
    // Arm auto-wake sleepers for all existing offline rooms on startup
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        arm_all_offline_sleepers();
    });

    // Background lifecycle watcher: play-time gem consumption + 5-min idle auto-stop (every 10s)
    tokio::spawn(async {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            auto_stop_expired_rooms();
        }
    });

    let listener = TcpListener::bind("0.0.0.0:8080")
        .await
        .expect("Failed to bind panel port 8080");
    println!("[Zelria Panel] Standalone panel listening on http://0.0.0.0:8080");

    loop {
        let Ok((mut socket, _)) = listener.accept().await else {
            continue;
        };
        tokio::spawn(async move {
            let mut buf = [0u8; 8192];
            let Ok(n) = socket.read(&mut buf).await else {
                return;
            };
            if n == 0 {
                return;
            }
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            let mut parts = first_line.split_whitespace();
            let method = parts.next().unwrap_or("GET");
            let full_path = parts.next().unwrap_or("/");
            let (path, query) = full_path.split_once('?').unwrap_or((full_path, ""));
            let body_str = req.split("\r\n\r\n").nth(1).unwrap_or("").trim();
            let is_panel_host = req
                .lines()
                .filter(|l| {
                    let lo = l.to_ascii_lowercase();
                    lo.starts_with("host:") || lo.starts_with("x-forwarded-host:")
                })
                .any(|l| { let v = l.to_ascii_lowercase(); v.contains("panel.") || v.contains("p.zelria.") });
            let is_error_host = req
                .lines()
                .filter(|l| {
                    let lo = l.to_ascii_lowercase();
                    lo.starts_with("host:") || lo.starts_with("x-forwarded-host:")
                })
                .any(|l| l.to_ascii_lowercase().contains("error."));

            let trimmed_path = path.trim_matches('/').to_ascii_lowercase();
            if method == "GET" && path == "/download/zelria.apk" {
                if let Ok(bytes) = fs::read("assets/zelria.apk") {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.android.package-archive\r\nContent-Disposition: attachment; filename=\"zelria.apk\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        bytes.len()
                    );
                    let _ = socket.write_all(hdr.as_bytes()).await;
                    let _ = socket.write_all(&bytes).await;
                } else {
                    let msg = "APK not found";
                    let resp = format!("HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", msg.len(), msg);
                    let _ = socket.write_all(resp.as_bytes()).await;
                }
                return;
            }
            let is_known_error_id = method == "GET"
                && !trimmed_path.is_empty()
                && !trimmed_path.contains('/')
                && load_errors_db().contains_key(&trimmed_path);

            let (status, content_type, body) = if (is_error_host && method == "GET" && !path.starts_with("/api/")) || is_known_error_id {
                ("200 OK", "text/html; charset=utf-8", error_detail_html(&trimmed_path))
            } else {
                match (method, path) {
                ("GET", "/") | ("GET", "/index.html") => {
                    ("200 OK", "text/html; charset=utf-8", PANEL_HTML.to_string())
                }
                ("GET", "/panel") | ("GET", "/panel/") => {
                    ("200 OK", "text/html; charset=utf-8", PANEL_HTML.to_string())
                }
                ("GET", p) if p.starts_with("/server/") => {
                    ("200 OK", "text/html; charset=utf-8", PANEL_HTML.to_string())
                }
                ("GET", "/api/admin/overview") => {
                    if !is_admin_query(query) {
                        ("403 Forbidden", "application/json", r#"{"ok":false,"error":"forbidden"}"#.to_string())
                    } else {
                        ("200 OK", "application/json", admin_overview_json())
                    }
                }
                ("POST", "/api/admin/grant-gems") => {
                    if !is_admin_query(query) {
                        ("403 Forbidden", "application/json", r#"{"ok":false,"error":"forbidden"}"#.to_string())
                    } else {
                        ("200 OK", "application/json", admin_grant_gems_json(body_str))
                    }
                }
                ("POST", "/api/admin/room-action") => {
                    if !is_admin_query(query) {
                        ("403 Forbidden", "application/json", r#"{"ok":false,"error":"forbidden"}"#.to_string())
                    } else {
                        let act = query_param(query, "action").unwrap_or_else(|| "stop".to_string());
                        let _ = tenant_action(query, &act);
                        ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
                    }
                }
                ("POST", "/api/admin/ticket-reply") => {
                    if !is_admin_query(query) {
                        ("403 Forbidden", "application/json", r#"{"ok":false,"error":"forbidden"}"#.to_string())
                    } else {
                        let req: serde_json::Value = serde_json::from_str(body_str).unwrap_or_default();
                        let msg = req.get("message").and_then(|v| v.as_str()).unwrap_or("");
                        let payload = serde_json::json!({ "message": msg, "sender": "support" }).to_string();
                        ("200 OK", "application/json", reply_ticket_json(query, &payload))
                    }
                }
                ("POST", "/api/admin/ticket-close") => {
                    if !is_admin_query(query) {
                        ("403 Forbidden", "application/json", r#"{"ok":false,"error":"forbidden"}"#.to_string())
                    } else {
                        ("200 OK", "application/json", admin_close_ticket_json(query))
                    }
                }
                ("GET", "/login") | ("GET", "/login/") => {
                    ("200 OK", "text/html; charset=utf-8", LOGIN_HTML.to_string())
                }
                ("GET", "/auth/google") => ("200 OK", "text/html; charset=utf-8", google_oauth_redirect(false, query)),
                ("GET", "/auth/google/drive") => ("200 OK", "text/html; charset=utf-8", google_oauth_redirect(true, query)),
                ("GET", "/auth/google/callback") => ("200 OK", "text/html; charset=utf-8", google_oauth_callback(query)),
                ("GET", "/about") => ("200 OK", "text/html; charset=utf-8", about_html()),
                ("GET", "/privacy") => ("200 OK", "text/html; charset=utf-8", privacy_html()),
                ("GET", "/terms") => ("200 OK", "text/html; charset=utf-8", terms_html()),
                ("GET", "/contact") => ("200 OK", "text/html; charset=utf-8", contact_html()),
                ("GET", "/delete-account") => ("200 OK", "text/html; charset=utf-8", delete_account_html()),
                ("POST", "/api/delete-account") => ("200 OK", "application/json", delete_account_json(body_str)),
                ("POST", "/api/contact") => ("200 OK", "application/json", submit_contact_json(body_str)),
                ("GET", "/guides") => ("200 OK", "text/html; charset=utf-8", guides_index_html()),
                ("GET", "/guides/bedrock-connect") => ("200 OK", "text/html; charset=utf-8", article_connect_html()),
                ("GET", "/guides/server-optimization") => ("200 OK", "text/html; charset=utf-8", article_opt_html()),
                ("GET", "/guides/java-vs-bedrock") => ("200 OK", "text/html; charset=utf-8", article_editions_html()),
                ("GET", "/guides/world-backup-guide") => ("200 OK", "text/html; charset=utf-8", article_backup_html()),
                ("GET", "/guides/multiplayer-troubleshoot") => ("200 OK", "text/html; charset=utf-8", article_troubleshoot_html()),
                ("GET", "/guides/lag-reduction") => ("200 OK", "text/html; charset=utf-8", article_lag_html()),
                ("GET", "/guides/anti-griefing") => ("200 OK", "text/html; charset=utf-8", article_grief_html()),
                ("GET", "/guides/beginner-multiplayer") => ("200 OK", "text/html; charset=utf-8", article_beginner_html()),
                ("GET", "/robots.txt") => (
                    "200 OK",
                    "text/plain; charset=utf-8",
                    "User-agent: *\nAllow: /\nDisallow: /api/\nDisallow: /panel\nDisallow: /login\nDisallow: /auth/\nDisallow: /error/\nSitemap: https://zelria.net/sitemap.xml\n".to_string(),
                ),
                ("GET", "/sitemap.xml") => ("200 OK", "application/xml; charset=utf-8", sitemap_xml()),
                ("GET", "/ads.txt") => (
                    "200 OK",
                    "text/plain; charset=utf-8",
                    "google.com, pub-2770247932482616, DIRECT, f08c47fec0942fa0\n".to_string(),
                ),
                ("GET", "/sw.js") => (
                    "200 OK",
                    "application/javascript; charset=utf-8",
                    "self.options = {\n    \"domain\": \"3nbf4.com\",\n    \"zoneId\": 12497071\n}\nself.lary = \"\"\nimportScripts('https://3nbf4.com/act/files/service-worker.min.js?r=sw')\n".to_string(),
                ),
                ("GET", "/api/stats") => ("200 OK", "application/json", collect_stats()),
                ("GET", "/api/rooms") => ("200 OK", "application/json", list_rooms_json(query)),
                ("GET", "/api/my-server") => ("200 OK", "application/json", get_tenant_json(query)),
                ("POST", "/api/create-room") => ("200 OK", "application/json", create_tenant_json(query, body_str)),
                ("POST", "/api/delete-room") => ("200 OK", "application/json", delete_tenant_json(query)),
                ("POST", "/api/room/deposit") => ("200 OK", "application/json", deposit_room_gems_json(query, body_str)),
                ("POST", "/api/room/share-deposit") => ("200 OK", "application/json", share_deposit_room_gems_json(query, body_str)),
                ("GET", "/api/room/webhook") => ("200 OK", "application/json", get_room_webhook_json(query)),
                ("POST", "/api/room/webhook") => ("200 OK", "application/json", save_room_webhook_json(query, body_str)),
                ("POST", "/api/internal/error") => ("200 OK", "application/json", create_error_event_json(query)),
                ("GET", p) if p.starts_with("/api/error-status/") => {
                    let id = p.trim_start_matches("/api/error-status/").trim_matches('/');
                    ("200 OK", "application/json", error_status_json(id))
                }
                ("GET", p) if p.starts_with("/error/") => {
                    let id = p.trim_start_matches("/error/").trim_matches('/');
                    ("200 OK", "text/html; charset=utf-8", error_detail_html(id))
                }
                ("GET", "/api/logs") => ("200 OK", "application/json", collect_logs(query)),
                ("GET", "/api/players") => {
                    let resp = query_control("players")
                        .unwrap_or_else(|| r#"{"players":[]}"#.to_string());
                    ("200 OK", "application/json", resp)
                }
                ("GET", "/api/options") => ("200 OK", "application/json", read_options_json(query)),
                ("POST", "/api/options") => ("200 OK", "application/json", save_options_json(query, body_str)),
                ("GET", "/api/plugins") => ("200 OK", "application/json", list_plugins_json(query)),
                ("GET", "/api/files/list") => ("200 OK", "application/json", files_list_json(query)),
                ("GET", "/api/files/read") => ("200 OK", "application/json", files_read_json(query)),
                ("POST", "/api/files/write") => ("200 OK", "application/json", files_write_json(query, body_str)),
                ("POST", "/api/files/delete") => ("200 OK", "application/json", files_delete_json(query, body_str)),
                ("POST", "/api/world/reset") => ("200 OK", "application/json", reset_world_json(query)),
                ("POST", "/api/world/restore-autosnap") => ("200 OK", "application/json", restore_autosnap_json(query)),
                ("GET", "/api/gems") => ("200 OK", "application/json", get_gems_json(query)),
                ("POST", "/api/gems/reward") => ("200 OK", "application/json", reward_gems_json(query)),
                ("POST", "/api/gems/spend") => ("200 OK", "application/json", spend_gems_json(query, body_str)),
                ("GET", "/api/backups") => ("200 OK", "application/json", list_backups_json(query)),
                ("POST", "/api/backups/create") => ("200 OK", "application/json", create_backup_json(query)),
                ("POST", "/api/backups/restore") => ("200 OK", "application/json", restore_backup_json(query, body_str)),
                ("POST", "/api/backups/gdrive") => ("200 OK", "application/json", upload_backup_gdrive_json(query, body_str)),
                ("POST", "/api/register") => ("200 OK", "application/json", register_email_json(body_str)),
                ("POST", "/api/auth/google-token") => ("200 OK", "application/json", verify_google_id_token_json(body_str)),
                ("GET", "/api/tickets") => ("200 OK", "application/json", list_tickets_json(query)),
                ("POST", "/api/tickets/create") => ("200 OK", "application/json", create_ticket_json(query, body_str)),
                ("POST", "/api/tickets/reply") => ("200 OK", "application/json", reply_ticket_json(query, body_str)),
                ("POST", "/api/tickets/close") => ("200 OK", "application/json", close_ticket_json(query)),
                ("POST", "/api/server/start") => {
                    let res = match tenant_action(query, "start") {
                        Ok(()) => r#"{"ok":true}"#.to_string(),
                        Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                    };
                    ("200 OK", "application/json", res)
                }
                ("POST", "/api/server/stop") => {
                    let _ = tenant_action(query, "stop");
                    ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
                }
                ("POST", "/api/server/restart") => {
                    let res = match tenant_action(query, "restart") {
                        Ok(()) => r#"{"ok":true}"#.to_string(),
                        Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                    };
                    ("200 OK", "application/json", res)
                }
                ("POST", "/api/command") => {
                    let out = send_room_command(query, body_str);
                    let json = serde_json::json!({ "ok": true, "output": out }).to_string();
                    ("200 OK", "application/json", json)
                }
                _ => ("404 Not Found", "text/plain", "Not Found".to_string()),
                }
            };

            let resp = format!(
                "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n{}",
                status,
                content_type,
                body.len(),
                body
            );
            let _ = socket.write_all(resp.as_bytes()).await;
        });
    }
}

fn send_room_command(query: &str, raw_cmd: &str) -> String {
    let cmd = raw_cmd.trim();
    if cmd.is_empty() {
        return "コマンドが空です".to_string();
    }
    if let Some(slug) = query_param(query, "slug") {
        if !slug.contains("..") && !slug.contains('/') {
            let port = slug.strip_prefix("srv-").and_then(|p| p.parse::<u16>().ok()).unwrap_or(20000);
            if !is_tenant_online(port, &slug) {
                return "サーバーがオフラインです".to_string();
            }
            let cmd_in = format!("tenants/{}/cmd.in", slug);
            if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&cmd_in) {
                if writeln!(f, "{}", cmd).is_ok() {
                    return format!("コマンド送信: {}", cmd);
                }
            }
            return "コマンドの送信に失敗しました".to_string();
        }
    }
    query_control(&format!("cmd {}", cmd)).unwrap_or_else(|| "サーバーがオフラインです".to_string())
}

fn query_control(line: &str) -> Option<String> {
    let mut stream = TcpStream::connect(CONTROL_ADDR).ok()?;
    stream.write_all(line.as_bytes()).ok()?;
    stream.write_all(b"\n").ok()?;
    let mut out = String::new();
    stream.read_to_string(&mut out).ok()?;
    Some(out)
}

fn collect_stats() -> String {
    let active = Command::new("systemctl")
        .args(["is-active", "zelria.service"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "active")
        .unwrap_or(false);

    let df_out = Command::new("df")
        .args(["-BG", "--output=avail", "/"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    let disk_avail = df_out.lines().nth(1).unwrap_or("232G").trim().to_string();

    let load = fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| s.split_whitespace().next().map(|v| v.to_string()))
        .unwrap_or_else(|| "0.00".to_string());

    serde_json::json!({
        "online": active,
        "cpu_load": load,
        "disk_avail": disk_avail,
    })
    .to_string()
}

fn collect_logs(query: &str) -> String {
    if let Some(slug) = query_param(query, "slug") {
        if !slug.contains("..") && !slug.contains('/') {
            let log_path = format!("tenants/{}/server.log", slug);
            if let Ok(content) = fs::read_to_string(&log_path) {
                let all: Vec<&str> = content.lines().collect();
                let start = all.len().saturating_sub(45);
                return serde_json::json!({ "lines": &all[start..] }).to_string();
            }
            return serde_json::json!({ "lines": ["[待機中] サーバーを起動するとログが表示されます"] }).to_string();
        }
    }
    let out = Command::new("journalctl")
        .args(["-u", "zelria.service", "-n", "30", "--no-pager", "-o", "short"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    let lines: Vec<&str> = out.lines().collect();
    serde_json::json!({ "lines": lines }).to_string()
}

fn read_options_json(query: &str) -> String {
    if let Some(slug) = query_param(query, "slug") {
        if !slug.contains("..") && !slug.contains('/') {
            let p = format!("tenants/{}/options.json", slug);
            if let Ok(raw) = fs::read_to_string(&p) {
                if serde_json::from_str::<serde_json::Value>(&raw).is_ok() {
                    return raw;
                }
            }
        }
    }
    let raw = fs::read_to_string(CONFIG_PATH).unwrap_or_default();
    let val: toml::Value = toml::from_str(&raw).unwrap_or(toml::Value::Table(Default::default()));
    let server_name = val.get("server_name").and_then(|v| v.as_str()).unwrap_or("マイサーバー");
    let motd_line1 = val.get("motd_line1").and_then(|v| v.as_str()).unwrap_or("Zelria Server");
    let motd_line2 = val.get("motd_line2").and_then(|v| v.as_str()).unwrap_or("Powered by zelria.net");
    let max_players = val.get("max_players").and_then(|v| v.as_integer()).unwrap_or(20);
    let gamemode = val.get("default_gamemode").and_then(|v| v.as_str()).unwrap_or("Survival");
    let mob_spawning = val
        .get("features")
        .and_then(|f| f.get("enable_natural_mob_spawning"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    serde_json::json!({
        "server_name": server_name,
        "motd_line1": motd_line1,
        "motd_line2": motd_line2,
        "max_players": max_players,
        "default_gamemode": gamemode,
        "enable_natural_mob_spawning": mob_spawning,
    })
    .to_string()
}

fn save_options_json(query: &str, body: &str) -> String {
    let Ok(req) = serde_json::from_str::<serde_json::Value>(body) else {
        return r#"{"ok":false}"#.to_string();
    };
    if let Some(slug) = query_param(query, "slug") {
        if !slug.contains("..") && !slug.contains('/') {
            let dir = format!("tenants/{}", slug);
            let _ = fs::create_dir_all(&dir);
            if let Ok(out) = serde_json::to_string_pretty(&req) {
                let _ = fs::write(format!("{}/options.json", dir), out);
            }
            return r#"{"ok":true}"#.to_string();
        }
    }
    let raw = fs::read_to_string(CONFIG_PATH).unwrap_or_default();
    let mut val: toml::Value = toml::from_str(&raw).unwrap_or(toml::Value::Table(Default::default()));
    if let Some(tbl) = val.as_table_mut() {
        if let Some(s) = req.get("server_name").and_then(|v| v.as_str()) {
            tbl.insert("server_name".into(), toml::Value::String(s.to_string()));
        }
        if let Some(m1) = req.get("motd_line1").and_then(|v| v.as_str()) {
            tbl.insert("motd_line1".into(), toml::Value::String(m1.to_string()));
        }
        if let Some(m2) = req.get("motd_line2").and_then(|v| v.as_str()) {
            tbl.insert("motd_line2".into(), toml::Value::String(m2.to_string()));
        }
        if let Some(m) = req.get("max_players").and_then(|v| v.as_i64()) {
            tbl.insert("max_players".into(), toml::Value::Integer(m));
        }
        if let Some(g) = req.get("default_gamemode").and_then(|v| v.as_str()) {
            tbl.insert("default_gamemode".into(), toml::Value::String(g.to_string()));
        }
        if let Some(mob) = req.get("enable_natural_mob_spawning").and_then(|v| v.as_bool()) {
            if let Some(toml::Value::Table(ft)) = tbl.get_mut("features") {
                ft.insert("enable_natural_mob_spawning".into(), toml::Value::Boolean(mob));
            }
        }
    }
    if let Ok(out) = toml::to_string_pretty(&val) {
        let _ = fs::write(CONFIG_PATH, out);
    }
    r#"{"ok":true}"#.to_string()
}

fn google_oauth_redirect(with_drive: bool, query: &str) -> String {
    if let Ok(client_id) = std::env::var("GOOGLE_CLIENT_ID") {
        let redirect_uri = std::env::var("GOOGLE_REDIRECT_URI")
            .unwrap_or_else(|_| "https://zelria.net/auth/google/callback".to_string());
        let scope = if with_drive {
            "email%20profile%20https://www.googleapis.com/auth/drive.file"
        } else {
            "email%20profile"
        };
        let state = if query_param(query, "app").as_deref() == Some("android") {
            "&state=android"
        } else {
            ""
        };
        let url = format!(
            "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}{}",
            client_id, redirect_uri, scope, state
        );
        return format!(
            r#"<!DOCTYPE html><html><head><meta http-equiv="refresh" content="0;url={}"></head><body>Redirecting to Google...</body></html>"#,
            url
        );
    }
    legal_page(
        "Google ログイン設定",
        r#"<p>Google ログインを有効にするには、サーバーの環境変数に Google Cloud Console で取得した <code>GOOGLE_CLIENT_ID</code> を設定してください。</p>
<p>現在は下のボタンからメールアドレスでそのままログインできます。</p>
<p><a href="/login">ログイン画面へ戻る</a></p>"#,
    )
}

fn google_oauth_callback(query: &str) -> String {
    let code = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("code="))
        .unwrap_or("");
    if code.is_empty() {
        return legal_page("ログインエラー", "<p>認証コードが取得できませんでした。<a href=\"/login\">戻る</a></p>");
    }
    let client_id = std::env::var("GOOGLE_CLIENT_ID").unwrap_or_default();
    let client_secret = std::env::var("GOOGLE_CLIENT_SECRET").unwrap_or_default();
    let redirect_uri = std::env::var("GOOGLE_REDIRECT_URI")
        .unwrap_or_else(|_| "https://zelria.net/auth/google/callback".to_string());

    let token_out = Command::new("curl")
        .args([
            "-s", "-X", "POST", "https://oauth2.googleapis.com/token",
            "-d", &format!("code={}", code),
            "-d", &format!("client_id={}", client_id),
            "-d", &format!("client_secret={}", client_secret),
            "-d", &format!("redirect_uri={}", redirect_uri),
            "-d", "grant_type=authorization_code",
        ])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();

    let token_json: serde_json::Value = serde_json::from_str(&token_out).unwrap_or_default();
    let access_token = token_json.get("access_token").and_then(|v| v.as_str()).unwrap_or("");
    if access_token.is_empty() {
        return legal_page("ログインエラー", "<p>Google トークンの取得に失敗しました。<a href=\"/login\">戻る</a></p>");
    }

    let user_out = Command::new("curl")
        .args([
            "-s", "-H", &format!("Authorization: Bearer {}", access_token),
            "https://www.googleapis.com/oauth2/v2/userinfo",
        ])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();

    let user_json: serde_json::Value = serde_json::from_str(&user_out).unwrap_or_default();
    let email = user_json.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_ascii_lowercase();
    if email.is_empty() {
        return legal_page("ログインエラー", "<p>メールアドレスの取得に失敗しました。<a href=\"/login\">戻る</a></p>");
    }

    let mut users: Vec<String> = fs::read_to_string("users.json")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if !users.contains(&email) {
        users.push(email.clone());
        if let Ok(out) = serde_json::to_string_pretty(&users) {
            let _ = fs::write("users.json", out);
        }
    }
    let mut tokens: serde_json::Map<String, serde_json::Value> = fs::read_to_string("drive_tokens.json")
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    tokens.insert(email.clone(), serde_json::json!(access_token));
    if let Ok(out) = serde_json::to_string_pretty(&tokens) {
        let _ = fs::write("drive_tokens.json", out);
    }

    if query_param(query, "state").as_deref() == Some("android") {
        let deep_link = format!("zelria://auth?email={}", email);
        return format!(
            r#"<!DOCTYPE html><html lang="ja"><head><meta charset="UTF-8"><meta name="viewport" content="width=device-width,initial-scale=1.0"><meta http-equiv="refresh" content="0;url={deep_link}"><title>アプリへ戻っています…</title><style>body{{font-family:sans-serif;text-align:center;padding:60px 20px;background:#ecf0f1;color:#2c3e50}}a{{display:inline-block;margin-top:20px;background:#27ae60;color:#fff;padding:12px 26px;border-radius:6px;text-decoration:none;font-weight:700}}</style></head><body><h2>ログイン完了！</h2><p>Zelria アプリへ戻っています…</p><a href="{deep_link}">Zelria アプリを開く</a><script>location.href="{deep_link}";</script></body></html>"#
        );
    }

    format!(
        r#"<!DOCTYPE html><html><head><meta http-equiv="refresh" content="0;url=/panel?email={}"></head><body>ログインしています...</body></html>"#,
        email
    )
}

fn load_tenants() -> serde_json::Map<String, serde_json::Value> {
    fs::read_to_string("tenants.json")
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn query_param(query: &str, key: &str) -> Option<String> {
    let prefix = format!("{}=", key);
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix(&prefix))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn user_rooms_vec(val: &serde_json::Value) -> Vec<serde_json::Value> {
    if let Some(arr) = val.as_array() {
        arr.clone()
    } else if val.is_object() {
        vec![val.clone()]
    } else {
        vec![]
    }
}

fn count_room_players(slug: &str) -> u32 {
    let log_path = format!("tenants/{}/server.log", slug);
    let Ok(raw) = fs::read_to_string(&log_path) else {
        return 0;
    };
    let mut joined: i32 = 0;
    let mut left: i32 = 0;
    for line in raw.lines() {
        if line.contains("Player connected:") || line.contains("joined the game") || line.contains("Player spawned:") {
            joined += 1;
        }
        if line.contains("Player disconnected:") || line.contains("left the game") || line.contains("Player left:") {
            left += 1;
        }
    }
    (joined - left).max(0) as u32
}

fn room_idle_remaining(email: &str, slug: &str, online: bool) -> (u32, Option<u64>, bool) {
    if !online {
        let _ = fs::remove_file(format!("tenants/{}/idle_since.txt", slug));
        return (0, None, false);
    }
    let now = now_secs();
    let gdb = load_gems_db();
    let always_on_until = gdb
        .get(email)
        .and_then(|u| u.get("always_on_until"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let always_on = always_on_until > now;
    let players = count_room_players(slug);
    let idle_file = format!("tenants/{}/idle_since.txt", slug);
    if players > 0 || always_on {
        let _ = fs::remove_file(&idle_file);
        return (players, None, always_on);
    }
    let since = fs::read_to_string(&idle_file)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or_else(|| {
            let _ = fs::write(&idle_file, now.to_string());
            now
        });
    let elapsed = now.saturating_sub(since);
    let rem = 300u64.saturating_sub(elapsed);
    (0, Some(rem), false)
}

fn enrich_room(email: &str, info: &serde_json::Value) -> serde_json::Value {
    let port = info.get("port").and_then(|v| v.as_u64()).unwrap_or(20000) as u16;
    let slug = info.get("slug").and_then(|v| v.as_str()).unwrap_or("srv-20000");
    let name = info.get("name").and_then(|v| v.as_str()).unwrap_or("マイサーバー");
    let software = info.get("software").and_then(|v| v.as_str()).unwrap_or("bedrock_bds");
    let version = info.get("version").and_then(|v| v.as_str()).unwrap_or("1.26.70");
    let room_gems = info.get("room_gems").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let room = 101 + (port % 899);
    let host = std::env::var("GAME_HOST").unwrap_or_else(|_| "n1.addns.net".to_string());
    let online = is_tenant_online(port, slug);
    let (players_online, idle_remaining, always_on) = room_idle_remaining(email, slug, online);
    let sleeping = !online && sleepers_map().lock().map(|m| m.contains_key(&port)).unwrap_or(false);
    serde_json::json!({
        "exists": true,
        "email": email,
        "slug": slug,
        "host": host,
        "port": port,
        "room": room,
        "name": name,
        "software": software,
        "version": version,
        "online": online,
        "sleeping": sleeping,
        "room_gems": (room_gems * 100.0).round() / 100.0,
        "players_online": players_online,
        "idle_remaining": idle_remaining,
        "always_on": always_on,
    })
}

fn list_rooms_json(query: &str) -> String {
    let email = query_email(query);
    let tenants = load_tenants();
    let rooms: Vec<serde_json::Value> = tenants
        .get(&email)
        .map(user_rooms_vec)
        .unwrap_or_default()
        .iter()
        .map(|r| enrich_room(&email, r))
        .collect();
    serde_json::json!({ "rooms": rooms }).to_string()
}

fn find_room<'a>(rooms: &'a [serde_json::Value], slug: Option<&str>) -> Option<&'a serde_json::Value> {
    if let Some(s) = slug {
        if let Some(found) = rooms.iter().find(|r| r.get("slug").and_then(|v| v.as_str()) == Some(s)) {
            return Some(found);
        }
    }
    rooms.first()
}

fn get_tenant_json(query: &str) -> String {
    let email = query_email(query);
    let slug_q = query_param(query, "slug");
    let tenants = load_tenants();
    let rooms = tenants.get(&email).map(user_rooms_vec).unwrap_or_default();
    let Some(info) = find_room(&rooms, slug_q.as_deref()) else {
        return serde_json::json!({ "exists": false, "email": email }).to_string();
    };
    enrich_room(&email, info).to_string()
}

fn create_tenant_json(query: &str, body: &str) -> String {
    if std::env::var("ZELRIA_ALLOW_CREATE_ROOM").map(|v| v == "0" || v.eq_ignore_ascii_case("false")).unwrap_or(false) {
        return r#"{"ok":false,"error":"現在、新規サーバーの作成は管理者により制限されています"}"#.to_string();
    }
    let email = query_email(query);
    let req: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let name = req.get("name").and_then(|v| v.as_str()).unwrap_or("マイサーバー").trim();
    let name = if name.is_empty() { "マイサーバー" } else { name };
    let software = req.get("software").and_then(|v| v.as_str()).unwrap_or("bedrock_bds");
    let version = req.get("version").and_then(|v| v.as_str()).unwrap_or("1.26.70");

    let mut tenants = load_tenants();
    let mut rooms = tenants.get(&email).map(user_rooms_vec).unwrap_or_default();
    if rooms.len() >= 5 && email != "play-review@zelria.net" {
        return r#"{"ok":false,"error":"作成できる部屋は最大5部屋までです"}"#.to_string();
    }
    let mut used_ports: Vec<u16> = Vec::new();
    for val in tenants.values() {
        for r in user_rooms_vec(val) {
            if let Some(p) = r.get("port").and_then(|p| p.as_u64()) {
                used_ports.push(p as u16);
            }
        }
    }
    let mut seed = now_secs() ^ ((email.len() + rooms.len()) as u64 * 1315423911);
    let mut next_port = 20000u16 + (seed % 10000) as u16;
    while used_ports.contains(&next_port) {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        next_port = 20000u16 + (seed % 10000) as u16;
    }
    let slug = format!("srv-{}", next_port);
    let new_room = serde_json::json!({
        "slug": slug,
        "port": next_port,
        "name": name,
        "software": software,
        "version": version,
        "room_gems": 0.0,
    });
    rooms.push(new_room.clone());
    tenants.insert(email.clone(), serde_json::Value::Array(rooms));
    if let Ok(out) = serde_json::to_string_pretty(&tenants) {
        let _ = fs::write("tenants.json", out);
    }
    ensure_frpc_port(next_port);
    arm_sleeper(email.clone(), slug, next_port, name.to_string(), software.to_string());
    enrich_room(&email, &new_room).to_string()
}

fn deposit_room_gems_json(query: &str, body: &str) -> String {
    let email = query_email(query);
    let Some(target_slug) = query_param(query, "slug") else {
        return r#"{"ok":false,"error":"部屋が指定されていません"}"#.to_string();
    };
    let req: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let amount = req.get("amount").and_then(|v| v.as_u64()).unwrap_or(0);
    if amount == 0 || amount > 1000 {
        return r#"{"ok":false,"error":"投入するジェム数は1〜1000で指定してください"}"#.to_string();
    }
    let now = now_secs();
    let mut gdb = load_gems_db();
    let u = ensure_gem_user(&mut gdb, &email, now);
    let wallet = u.get("gems").and_then(|v| v.as_u64()).unwrap_or(0);
    if wallet < amount {
        return serde_json::json!({
            "ok": false,
            "error": format!("保有ジェムが足りません（現在 {} 💎）", wallet)
        })
        .to_string();
    }
    let mut tenants = load_tenants();
    let mut rooms = tenants.get(&email).map(user_rooms_vec).unwrap_or_default();
    let mut new_room_gems = None;
    for r in &mut rooms {
        if r.get("slug").and_then(|v| v.as_str()) == Some(target_slug.as_str()) {
            let cur = r.get("room_gems").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let updated = ((cur + amount as f64) * 100.0).round() / 100.0;
            r["room_gems"] = serde_json::json!(updated);
            new_room_gems = Some(updated);
            break;
        }
    }
    let Some(rg) = new_room_gems else {
        return r#"{"ok":false,"error":"部屋が見つかりません"}"#.to_string();
    };
    u["gems"] = serde_json::json!(wallet - amount);
    save_gems_db(&gdb);
    let mut target_info = None;
    for r in &rooms {
        if r.get("slug").and_then(|v| v.as_str()) == Some(target_slug.as_str()) {
            let p = r.get("port").and_then(|v| v.as_u64()).unwrap_or(19132) as u16;
            let n = r.get("name").and_then(|v| v.as_str()).unwrap_or("マイサーバー").to_string();
            let sw = r.get("software").and_then(|v| v.as_str()).unwrap_or("bedrock_bds").to_string();
            target_info = Some((p, n, sw));
            break;
        }
    }
    tenants.insert(email.clone(), serde_json::Value::Array(rooms));
    if let Ok(out) = serde_json::to_string_pretty(&tenants) {
        let _ = fs::write("tenants.json", out);
    }
    // Re-arm sleeper so updated room_gems & wake URL take effect immediately if sleeping
    if let Some((p, n, sw)) = target_info {
        if p != 19132 && !is_tenant_online(p, &target_slug) {
            disarm_sleeper(p);
            let e_c = email;
            let s_c = target_slug;
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                arm_sleeper(e_c, s_c, p, n, sw);
            });
        }
    }
    serde_json::json!({
        "ok": true,
        "room_gems": rg,
        "wallet_gems": wallet - amount,
        "message": format!("この部屋に {} 💎 を投入しました（部屋残高: {:.1} 💎）", amount, rg)
    })
    .to_string()
}

fn share_deposit_room_gems_json(query: &str, body: &str) -> String {
    let sender_email = query_email(query);
    let req: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let target = req.get("target").and_then(|v| v.as_str()).unwrap_or("").trim();
    let amount = req.get("amount").and_then(|v| v.as_u64()).unwrap_or(0);
    if target.is_empty() || amount == 0 || amount > 1000 {
        return r#"{"ok":false,"error":"対象の部屋番号/IDと投入数（1〜1000）を入力してください"}"#.to_string();
    }
    let now = now_secs();
    let mut gdb = load_gems_db();
    let u = ensure_gem_user(&mut gdb, &sender_email, now);
    let wallet = u.get("gems").and_then(|v| v.as_u64()).unwrap_or(0);
    if wallet < amount {
        return serde_json::json!({
            "ok": false,
            "error": format!("保有ジェムが足りません（現在 {} 💎）", wallet)
        })
        .to_string();
    }

    let target_num = target.trim_end_matches("号室").parse::<u16>().ok();
    let mut tenants = load_tenants();
    let mut found: Option<(String, String, u16, String, String, f64)> = None;

    for (owner_email, rooms_val) in tenants.iter_mut() {
        let mut rooms = user_rooms_vec(rooms_val);
        let mut hit = false;
        for r in &mut rooms {
            let slug = r.get("slug").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let port = r.get("port").and_then(|v| v.as_u64()).unwrap_or(20000) as u16;
            let room_num = 101 + (port % 899);
            if slug.eq_ignore_ascii_case(target) || target_num == Some(room_num) {
                let cur = r.get("room_gems").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let updated = ((cur + amount as f64) * 100.0).round() / 100.0;
                r["room_gems"] = serde_json::json!(updated);
                let name = r.get("name").and_then(|v| v.as_str()).unwrap_or("マイサーバー").to_string();
                let sw = r.get("software").and_then(|v| v.as_str()).unwrap_or("bedrock_bds").to_string();
                found = Some((owner_email.clone(), slug, port, name, sw, updated));
                hit = true;
                break;
            }
        }
        if hit {
            *rooms_val = serde_json::Value::Array(rooms);
            break;
        }
    }

    let Some((owner_email, slug, port, name, sw, new_rg)) = found else {
        return r#"{"ok":false,"error":"指定された部屋番号または部屋IDが見つかりません"}"#.to_string();
    };

    u["gems"] = serde_json::json!(wallet - amount);
    save_gems_db(&gdb);
    if let Ok(out) = serde_json::to_string_pretty(&tenants) {
        let _ = fs::write("tenants.json", out);
    }
    if port != 19132 && !is_tenant_online(port, &slug) {
        disarm_sleeper(port);
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            arm_sleeper(owner_email, slug, port, name, sw);
        });
    } else {
        send_discord_webhook(
            &slug,
            "💎 ジェムが割り勘投入されました",
            &format!("{} から {} 💎 が投入されました（部屋残高: {:.1} 💎）", sender_email, amount, new_rg),
            3066993,
        );
    }

    serde_json::json!({
        "ok": true,
        "room_gems": new_rg,
        "wallet_gems": wallet - amount,
        "message": format!("{} 💎 を割り勘投入しました！（部屋残高: {:.1} 💎）", amount, new_rg)
    })
    .to_string()
}

fn send_discord_webhook(slug: &str, title: &str, desc: &str, color: u32) {
    let wh_path = format!("tenants/{}/webhook.txt", slug);
    let Ok(url) = fs::read_to_string(&wh_path) else {
        return;
    };
    let url = url.trim().to_string();
    if !url.starts_with("https://discord.com/api/webhooks/") && !url.starts_with("https://discordapp.com/api/webhooks/") {
        return;
    }
    let payload = serde_json::json!({
        "username": "Zelria サーバー通知",
        "embeds": [{
            "title": title,
            "description": desc,
            "color": color
        }]
    })
    .to_string();
    std::thread::spawn(move || {
        let _ = Command::new("curl")
            .args(["-s", "-m", "5", "-X", "POST", "-H", "Content-Type: application/json", "-d", &payload, &url])
            .output();
    });
}

fn get_room_webhook_json(query: &str) -> String {
    let Some(slug) = query_param(query, "slug") else {
        return r#"{"ok":false,"url":""}"#.to_string();
    };
    if slug.contains("..") || slug.contains('/') {
        return r#"{"ok":false,"url":""}"#.to_string();
    }
    let url = fs::read_to_string(format!("tenants/{}/webhook.txt", slug))
        .unwrap_or_default()
        .trim()
        .to_string();
    serde_json::json!({ "ok": true, "url": url }).to_string()
}

fn save_room_webhook_json(query: &str, body: &str) -> String {
    let Some(slug) = query_param(query, "slug") else {
        return r#"{"ok":false,"error":"部屋が指定されていません"}"#.to_string();
    };
    if slug.contains("..") || slug.contains('/') {
        return r#"{"ok":false,"error":"不正な部屋IDです"}"#.to_string();
    }
    let req: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let url = req.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
    if !url.is_empty()
        && !url.starts_with("https://discord.com/api/webhooks/")
        && !url.starts_with("https://discordapp.com/api/webhooks/")
    {
        return r#"{"ok":false,"error":"Discord Webhook URL（https://discord.com/api/webhooks/...）を入力してください"}"#.to_string();
    }
    let dir = format!("tenants/{}", slug);
    let _ = fs::create_dir_all(&dir);
    let wh_path = format!("{}/webhook.txt", dir);
    if url.is_empty() {
        let _ = fs::remove_file(&wh_path);
        return r#"{"ok":true,"message":"Discord 通知をオフにしました"}"#.to_string();
    }
    let _ = fs::write(&wh_path, url);
    send_discord_webhook(&slug, "🔔 Discord 通知が有効になりました", "サーバーの起動・自動スリープ・ジェム残高低下をこのチャンネルへお知らせします。", 3447003);
    r#"{"ok":true,"message":"Discord Webhook を保存しました（テスト通知を送信しました）"}"#.to_string()
}

fn delete_tenant_json(query: &str) -> String {
    let email = query_email(query);
    let Some(target_slug) = query_param(query, "slug") else {
        return r#"{"ok":false}"#.to_string();
    };
    let _ = tenant_action(query, "stop");
    let mut tenants = load_tenants();
    let mut rooms = tenants.get(&email).map(user_rooms_vec).unwrap_or_default();
    for r in &rooms {
        if r.get("slug").and_then(|v| v.as_str()) == Some(target_slug.as_str()) {
            if let Some(p) = r.get("port").and_then(|v| v.as_u64()) {
                disarm_sleeper(p as u16);
            }
        }
    }
    rooms.retain(|r| r.get("slug").and_then(|v| v.as_str()) != Some(target_slug.as_str()));
    tenants.insert(email, serde_json::Value::Array(rooms));
    if let Ok(out) = serde_json::to_string_pretty(&tenants) {
        let _ = fs::write("tenants.json", out);
    }
    r#"{"ok":true}"#.to_string()
}

fn is_tenant_online(port: u16, slug: &str) -> bool {
    if port == 19132 {
        return Command::new("systemctl")
            .args(["is-active", "zelria.service"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "active")
            .unwrap_or(false);
    }
    let unit = format!("zelria-room-{}.service", slug);
    let unit_active = Command::new("systemctl")
        .args(["is-active", &unit])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "active")
        .unwrap_or(false);
    if unit_active {
        return true;
    }
    let pid_file = format!("tenants/{}/server.pid", slug);
    if let Ok(pid_str) = fs::read_to_string(&pid_file) {
        if let Ok(pid) = pid_str.trim().parse::<u32>() {
            return std::path::Path::new(&format!("/proc/{}", pid)).exists();
        }
    }
    false
}

fn stop_room_unit(slug: &str) {
    let unit = format!("zelria-room-{}.service", slug);
    let _ = Command::new("sudo").args(["systemctl", "stop", &unit]).status();
    let _ = Command::new("sudo").args(["systemctl", "reset-failed", &unit]).status();
    let pid_file = format!("tenants/{}/server.pid", slug);
    if let Ok(pid_str) = fs::read_to_string(&pid_file) {
        let _ = Command::new("kill").arg(pid_str.trim()).status();
        let _ = fs::remove_file(&pid_file);
    }
}

fn auto_stop_expired_rooms() {
    let mut tenants = load_tenants();
    let mut changed = false;
    let mut to_rearm: Vec<(String, String, u16, String, String)> = Vec::new();

    for (email, rooms_val) in tenants.iter_mut() {
        let mut rooms = user_rooms_vec(rooms_val);
        let mut user_changed = false;
        for r in &mut rooms {
            let port = r.get("port").and_then(|v| v.as_u64()).unwrap_or(19132) as u16;
            let slug = r.get("slug").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let name = r.get("name").and_then(|v| v.as_str()).unwrap_or("マイサーバー").to_string();
            let software = r.get("software").and_then(|v| v.as_str()).unwrap_or("bedrock_bds").to_string();
            if port == 19132 || slug.is_empty() {
                continue;
            }
            if !is_tenant_online(port, &slug) {
                // Ensure offline rooms always have their auto-wake sleeper armed
                let is_armed = sleepers_map().lock().map(|m| m.contains_key(&port)).unwrap_or(false);
                if !is_armed {
                    to_rearm.push((email.clone(), slug, port, name, software));
                }
                continue;
            }
            let players = count_room_players(&slug);
            if players > 0 {
                // Consume room gems ONLY while players are online: 1.0 gem / hour (10s tick)
                let cur = r.get("room_gems").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let next = (cur - (10.0 / 3600.0)).max(0.0);
                r["room_gems"] = serde_json::json!((next * 10000.0).round() / 10000.0);
                user_changed = true;
                let _ = fs::remove_file(format!("tenants/{}/idle_since.txt", slug));
                if next <= 0.0 {
                    println!("[AutoStop] Room {} ({}) ran out of gems -> stopping", slug, email);
                    send_discord_webhook(&slug, "⚠️ ジェム残高が 0 になりました", "部屋のジェムが空になったためサーバーを停止しました。管理パネルからジェムを投入してください。", 15158332);
                    stop_room_unit(&slug);
                    to_rearm.push((email.clone(), slug, port, name, software));
                }
            } else {
                // 0 players: NO gem consumption, 5-minute idle auto-stop countdown
                let (_, idle_rem, _) = room_idle_remaining(email, &slug, true);
                if idle_rem == Some(0) {
                    println!("[AutoStop] Stopping 5-min idle room {} ({})", slug, email);
                    save_autosnap(&slug);
                    send_discord_webhook(&slug, "💤 無人5分で自動スリープしました", "プレイヤーが0人の状態が5分間続いたため、省電力スリープへ移行しました。次回参加時に自動起動します。", 3447003);
                    stop_room_unit(&slug);
                    let _ = fs::remove_file(format!("tenants/{}/idle_since.txt", slug));
                    to_rearm.push((email.clone(), slug, port, name, software));
                }
            }
        }
        if user_changed {
            *rooms_val = serde_json::Value::Array(rooms);
            changed = true;
        }
    }
    if changed {
        if let Ok(out) = serde_json::to_string_pretty(&tenants) {
            let _ = fs::write("tenants.json", out);
        }
    }
    for (email, slug, port, name, software) in to_rearm {
        arm_sleeper(email, slug, port, name, software);
    }
}

fn get_room_gems(email: &str, slug: &str) -> f64 {
    let tenants = load_tenants();
    let rooms = tenants.get(email).map(user_rooms_vec).unwrap_or_default();
    rooms
        .iter()
        .find(|r| r.get("slug").and_then(|v| v.as_str()) == Some(slug))
        .and_then(|r| r.get("room_gems"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
}

fn disarm_sleeper(port: u16) {
    if let Ok(mut map) = sleepers_map().lock() {
        if let Some(tx) = map.remove(&port) {
            let _ = tx.send(true);
        }
    }
}

fn arm_all_offline_sleepers() {
    let tenants = load_tenants();
    for (email, rooms_val) in tenants {
        for r in user_rooms_vec(&rooms_val) {
            let port = r.get("port").and_then(|v| v.as_u64()).unwrap_or(19132) as u16;
            let slug = r.get("slug").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let name = r.get("name").and_then(|v| v.as_str()).unwrap_or("マイサーバー").to_string();
            let software = r.get("software").and_then(|v| v.as_str()).unwrap_or("bedrock_bds").to_string();
            if port != 19132 && !slug.is_empty() && !is_tenant_online(port, &slug) {
                ensure_frpc_port(port);
                arm_sleeper(email.clone(), slug, port, name, software);
            }
        }
    }
}

fn write_varint(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn mc_packet(id: u32, payload: &[u8]) -> Vec<u8> {
    let mut inner = Vec::new();
    write_varint(id, &mut inner);
    inner.extend_from_slice(payload);
    let mut out = Vec::new();
    write_varint(inner.len() as u32, &mut out);
    out.extend_from_slice(&inner);
    out
}

fn mc_string(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(s.len() as u32, &mut out);
    out.extend_from_slice(s.as_bytes());
    out
}

const STARTING_MSG: &str = "サーバー起動中です。もう一度試してください。\nThe server is starting up. Please try again.";
const NO_GEMS_MSG: &str = "この部屋のジェム残高が 0 です。\nzelria.net からジェムを投入してください。\nNo room gems remaining. Please deposit gems at zelria.net.";

fn read_varint(buf: &[u8]) -> Option<(u32, usize)> {
    let mut val = 0u32;
    let mut shift = 0u32;
    for (i, &b) in buf.iter().take(5).enumerate() {
        val |= ((b & 0x7F) as u32) << shift;
        if b & 0x80 == 0 {
            return Some((val, i + 1));
        }
        shift += 7;
    }
    None
}

fn bedrock_encap_reliable(seq: u32, rel_idx: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + 6 + payload.len());
    out.push(0x84);
    out.extend_from_slice(&seq.to_le_bytes()[..3]);
    out.push(0x40); // RELIABLE
    out.extend_from_slice(&((payload.len() as u16) * 8).to_be_bytes());
    out.extend_from_slice(&rel_idx.to_le_bytes()[..3]);
    out.extend_from_slice(payload);
    out
}

fn raknet_ack(seq_bytes: &[u8]) -> [u8; 7] {
    [0xC0, 0x00, 0x01, 0x01, seq_bytes[0], seq_bytes[1], seq_bytes[2]]
}

fn extract_raknet_frames(data: &[u8]) -> Vec<&[u8]> {
    let mut frames = Vec::new();
    if data.len() < 4 {
        return frames;
    }
    let mut i = 4usize;
    while i + 3 <= data.len() {
        let flags = data[i];
        let reliability = (flags >> 5) & 0x07;
        let has_split = (flags & 0x10) != 0;
        let bit_len = u16::from_be_bytes([data[i + 1], data[i + 2]]) as usize;
        let byte_len = (bit_len + 7) / 8;
        i += 3;
        if matches!(reliability, 2 | 3 | 4 | 6 | 7) {
            i += 3; // reliable message index
        }
        if matches!(reliability, 1 | 4) {
            i += 3; // sequenced index
        }
        if matches!(reliability, 1 | 3 | 4 | 7) {
            i += 4; // ordered index (3) + channel (1)
        }
        if has_split {
            i += 10; // count(4) + id(2) + index(4)
        }
        if i + byte_len > data.len() {
            break;
        }
        frames.push(&data[i..i + byte_len]);
        i += byte_len;
    }
    frames
}

fn bedrock_game_batch(inner_pkt: &[u8], with_comp_header: bool) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(0xFE);
    if with_comp_header {
        out.push(0xFF); // No compression
    }
    write_varint(inner_pkt.len() as u32, &mut out);
    out.extend_from_slice(inner_pkt);
    out
}

fn bedrock_disconnect_packet(msg: &str) -> Vec<u8> {
    let mut inner = Vec::new();
    write_varint(0x05, &mut inner); // ID_DISCONNECT
    write_varint(0, &mut inner); // reason: Disconnected
    inner.push(0x00); // hide_disconnect_screen = false
    inner.extend_from_slice(&mc_string(msg));
    inner.extend_from_slice(&mc_string(msg)); // filtered_message
    bedrock_game_batch(&inner, true)
}

fn bedrock_network_settings_packet() -> Vec<u8> {
    let mut inner = Vec::new();
    write_varint(0x8F, &mut inner); // NetworkSettings (143)
    inner.extend_from_slice(&1u16.to_le_bytes()); // compression threshold
    inner.extend_from_slice(&0xFFFFu16.to_le_bytes()); // algorithm: None
    inner.push(0x00); // client_throttle_enabled
    inner.push(0x00); // client_throttle_threshold
    inner.extend_from_slice(&0.0f32.to_le_bytes()); // client_throttle_scalar
    bedrock_game_batch(&inner, false)
}

fn raknet_addr_v4(peer: std::net::SocketAddr) -> Vec<u8> {
    let mut v = vec![4u8];
    match peer {
        std::net::SocketAddr::V4(a) => {
            for b in a.ip().octets() {
                v.push(!b);
            }
            v.extend_from_slice(&a.port().to_be_bytes());
        }
        _ => v.extend_from_slice(&[0x80, 0xFF, 0xFF, 0xFE, 0x4A, 0xBC]),
    }
    v
}

async fn send_bedrock_disconnect_over_raknet(udp: &UdpSocket, first_peer: std::net::SocketAddr, first_len: usize, msg: &str) {
    let magic: [u8; 16] = [0x00,0xff,0xff,0x00,0xfe,0xfe,0xfe,0xfe,0xfd,0xfd,0xfd,0xfd,0x12,0x34,0x56,0x78];
    let mtu = (first_len.clamp(400, 1492)) as u16;
    let mut r1 = Vec::with_capacity(28);
    r1.push(0x06);
    r1.extend_from_slice(&magic);
    r1.extend_from_slice(&1234567890u64.to_be_bytes());
    r1.push(0x00);
    r1.extend_from_slice(&mtu.to_be_bytes());
    let _ = udp.send_to(&r1, first_peer).await;

    let mut seq = 0u32;
    let mut rel = 0u32;
    let mut sent_ns = false;
    let mut buf = [0u8; 1500];
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(2000);
    while tokio::time::Instant::now() < deadline {
        let Ok(Ok((n, peer))) = tokio::time::timeout(
            std::time::Duration::from_millis(400),
            udp.recv_from(&mut buf),
        ).await else {
            break;
        };
        if n == 0 || peer != first_peer {
            continue;
        }
        match buf[0] {
            0x07 if n >= 26 => {
                let req_mtu = u16::from_be_bytes([buf[n - 10], buf[n - 9]]).clamp(400, 1492);
                let mut r2 = Vec::with_capacity(35);
                r2.push(0x08);
                r2.extend_from_slice(&magic);
                r2.extend_from_slice(&1234567890u64.to_be_bytes());
                r2.extend_from_slice(&raknet_addr_v4(peer));
                r2.extend_from_slice(&req_mtu.to_be_bytes());
                r2.push(0x00);
                let _ = udp.send_to(&r2, peer).await;
            }
            0x80..=0x8F if n >= 4 => {
                let _ = udp.send_to(&raknet_ack(&buf[1..4]), peer).await;
                let mut done = false;
                for frame in extract_raknet_frames(&buf[..n]) {
                    if frame.is_empty() {
                        continue;
                    }
                    match frame[0] {
                        0x09 if frame.len() >= 17 => {
                            let req_time = &frame[9..17];
                            let mut acc = Vec::with_capacity(96);
                            acc.push(0x10);
                            acc.extend_from_slice(&raknet_addr_v4(peer));
                            acc.extend_from_slice(&0u16.to_be_bytes());
                            for _ in 0..10 {
                                acc.extend_from_slice(&[4, 127, 0, 0, 1, 0, 0]);
                            }
                            acc.extend_from_slice(req_time);
                            acc.extend_from_slice(&(now_secs() * 1000).to_be_bytes());
                            let pkt = bedrock_encap_reliable(seq, rel, &acc);
                            seq += 1;
                            rel += 1;
                            let _ = udp.send_to(&pkt, peer).await;
                        }
                        0xFE => {
                            if !sent_ns {
                                sent_ns = true;
                                let ns = bedrock_encap_reliable(seq, rel, &bedrock_network_settings_packet());
                                seq += 1;
                                rel += 1;
                                let _ = udp.send_to(&ns, peer).await;
                            } else {
                                let dc = bedrock_encap_reliable(seq, rel, &bedrock_disconnect_packet(msg));
                                seq += 1;
                                rel += 1;
                                let _ = udp.send_to(&dc, peer).await;
                                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                                done = true;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                if done {
                    break;
                }
            }
            _ => {}
        }
    }
}

fn arm_sleeper(email: String, slug: String, port: u16, name: String, software: String) {
    if port == 19132 || is_tenant_online(port, &slug) {
        return;
    }
    let (tx, mut rx) = tokio::sync::watch::channel(false);
    {
        let Ok(mut map) = sleepers_map().lock() else { return };
        if map.contains_key(&port) {
            return;
        }
        map.insert(port, tx);
    }

    tokio::spawn(async move {
        // For Bedrock 1.26.70 rooms, run ultra-lightweight zelria-engine (~1.7MB) in sleep-disconnect mode
        // so NetherNet WebRTC + RakNet both show the exact native Minecraft Disconnect screen!
        if software == "bedrock_bds" || software == "bedrock_zelria" {
            let rg = get_room_gems(&email, &slug);
            let sleep_dir = format!("tenants/{}/sleep", slug);
            let _ = fs::create_dir_all(&sleep_dir);
            let raw_cfg = fs::read_to_string(CONFIG_PATH).unwrap_or_default();
            let motd1 = if rg > 0.0 {
                format!("§a[スリープ中] {}", name)
            } else {
                format!("§c[ジェム不足] {}", name)
            };
            let motd2 = if rg > 0.0 {
                format!("§f参加で自動起動 (残高:{:.1}💎)", rg)
            } else {
                "§fzelria.net からジェムを投入".to_string()
            };
            let mut cfg_val: toml::Value = toml::from_str(&raw_cfg).unwrap_or(toml::Value::Table(Default::default()));
            if let Some(tbl) = cfg_val.as_table_mut() {
                tbl.insert("port".into(), toml::Value::Integer(port as i64));
                tbl.insert("server_name".into(), toml::Value::String(name.clone()));
                tbl.insert("motd_line1".into(), toml::Value::String(motd1));
                tbl.insert("motd_line2".into(), toml::Value::String(motd2));
                tbl.insert("minecraft_version".into(), toml::Value::String("1.26.70".to_string()));
            }
            if let Ok(out) = toml::to_string_pretty(&cfg_val) {
                let _ = fs::write(format!("{}/zelria.toml", sleep_dir), out);
            }
            let msg = if rg > 0.0 { STARTING_MSG } else { NO_GEMS_MSG };
            let err_code = if rg > 0.0 { "SERVER_STARTING" } else { "NO_GEMS" };
            let err_api = format!(
                "http://127.0.0.1:8080/api/internal/error?email={}&slug={}&code={}",
                email, slug, err_code
            );
            let wake_url = if rg > 0.0 {
                format!("http://127.0.0.1:8080/api/server/start?email={}&slug={}", email, slug)
            } else {
                String::new()
            };
            let sleep_log = fs::File::create(format!("{}/sleep.log", sleep_dir)).ok();
            let mut cmd = Command::new("/home/sdj/ZelriaEngine/target/release/zelria-engine");
            cmd.current_dir(&sleep_dir)
                .env("ZELRIA_SLEEP_MSG", msg)
                .env("ZELRIA_ERROR_API", err_api)
                .env("ZELRIA_WAKE_URL", wake_url)
                .env("ZELRIA_EXTERNAL_IP", "129.225.186.63");
            if let Some(lf) = sleep_log {
                if let Ok(lf2) = lf.try_clone() {
                    cmd.stdout(lf).stderr(lf2);
                }
            }
            if let Ok(mut child) = cmd.spawn() {
                println!("[Sleeper] Armed Bedrock 1.26.70 NetherNet sleeper (PID {}) on port {} for {}", child.id(), port, slug);
                let _ = rx.changed().await;
                let _ = child.kill();
                let _ = child.wait();
            }
            if let Ok(mut map) = sleepers_map().lock() {
                map.remove(&port);
            }
            return;
        }

        let tcp_opt = TcpListener::bind(("0.0.0.0", port)).await.ok();
        let udp_opt = UdpSocket::bind(("0.0.0.0", port)).await.ok();
        if tcp_opt.is_none() && udp_opt.is_none() {
            if let Ok(mut map) = sleepers_map().lock() {
                map.remove(&port);
            }
            return;
        }
        println!("[Sleeper] Armed auto-wake on port {} for {} ({})", port, slug, software);
        let mut udp_buf = [0u8; 1500];
        let mut should_wake = false;

        loop {
            tokio::select! {
                _ = rx.changed() => {
                    if *rx.borrow() {
                        break;
                    }
                }
                res = async {
                    match &tcp_opt {
                        Some(l) => l.accept().await,
                        None => std::future::pending().await,
                    }
                } => {
                    if let Ok((mut sock, _)) = res {
                        let mut buf = [0u8; 512];
                        let n = tokio::time::timeout(
                            std::time::Duration::from_millis(800),
                            sock.read(&mut buf),
                        ).await.ok().and_then(|r| r.ok()).unwrap_or(0);
                        if n == 0 {
                            continue;
                        }
                        let rg = get_room_gems(&email, &slug);
                        // Bedrock 1.26.70 NetherNet HTTP join request (GET / POST)
                        if buf[..n].starts_with(b"GET ") || buf[..n].starts_with(b"POST ") {
                            let body = if rg > 0.0 { STARTING_MSG } else { NO_GEMS_MSG };
                            let resp = format!("HTTP/1.1 503 Service Unavailable\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
                            let _ = sock.write_all(resp.as_bytes()).await;
                            if rg > 0.0 {
                                should_wake = true;
                                break;
                            }
                            continue;
                        }
                        // Java Minecraft protocol Handshake: parse first VarInt packet length to get exact next_state
                        let next_state = if let Some((pkt_len, hdr_len)) = read_varint(&buf[..n]) {
                            let end = (hdr_len + pkt_len as usize).min(n);
                            buf[end.saturating_sub(1)]
                        } else {
                            buf[n.saturating_sub(1)]
                        };
                        if next_state == 1 {
                            let desc = if rg > 0.0 {
                                format!("§a[スリープ中] §f参加すると自動起動します！ §b(残高: {:.1}💎)", rg)
                            } else {
                                "§c[ジェム不足] §fzelria.net から部屋にジェムを投入してください".to_string()
                            };
                            let status_json = serde_json::json!({
                                "version": { "name": "Zelria AutoWake", "protocol": 769 },
                                "players": { "max": 20, "online": 0 },
                                "description": { "text": desc }
                            }).to_string();
                            let pkt = mc_packet(0x00, &mc_string(&status_json));
                            let _ = sock.write_all(&pkt).await;
                            let mut pbuf = [0u8; 32];
                            if let Ok(Ok(pn)) = tokio::time::timeout(std::time::Duration::from_millis(500), sock.read(&mut pbuf)).await {
                                if pn > 0 {
                                    let _ = sock.write_all(&pbuf[..pn]).await;
                                }
                            }
                        } else if next_state == 2 {
                            let code = if rg > 0.0 { "SERVER_STARTING" } else { "NO_GEMS" };
                            let (_, msg_text) = create_error_event(&email, &slug, code);
                            let msg = serde_json::json!({ "text": msg_text }).to_string();
                            let pkt = mc_packet(0x00, &mc_string(&msg));
                            let _ = sock.write_all(&pkt).await;
                            let _ = sock.flush().await;
                            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                            if rg > 0.0 {
                                should_wake = true;
                                break;
                            }
                        }
                    }
                }
                res = async {
                    match &udp_opt {
                        Some(u) => u.recv_from(&mut udp_buf).await,
                        None => std::future::pending().await,
                    }
                } => {
                    if let Ok((n, peer)) = res {
                        if n == 0 {
                            continue;
                        }
                        let pid = udp_buf[0];
                        let rg = get_room_gems(&email, &slug);
                        if (pid == 0x01 || pid == 0x02) && n >= 9 {
                            // RakNet Unconnected Ping -> reply with Pong without waking
                            let client_time = &udp_buf[1..9];
                            let magic: [u8; 16] = [0x00,0xff,0xff,0x00,0xfe,0xfe,0xfe,0xfe,0xfd,0xfd,0xfd,0xfd,0x12,0x34,0x56,0x78];
                            let motd = if rg > 0.0 {
                                format!("MCPE;§a[スリープ中] {};944;1.26.70;0;20;1234567890;§f参加で自動起動 (残高:{:.1});Survival;1;{};{};", name, rg, port, port)
                            } else {
                                format!("MCPE;§c[ジェム不足] {};944;1.26.70;0;20;1234567890;§fzelria.netで投入;Survival;1;{};{};", name, port, port)
                            };
                            let mut pong = Vec::with_capacity(35 + motd.len());
                            pong.push(0x1c);
                            pong.extend_from_slice(client_time);
                            pong.extend_from_slice(&1234567890u64.to_be_bytes());
                            pong.extend_from_slice(&magic);
                            pong.extend_from_slice(&(motd.len() as u16).to_be_bytes());
                            pong.extend_from_slice(motd.as_bytes());
                            if let Some(u) = &udp_opt {
                                let _ = u.send_to(&pong, peer).await;
                            }
                        } else if pid == 0x05 {
                            // RakNet OpenConnectionRequest1 -> send exact Disconnect screen, then wake!
                            let msg = if rg > 0.0 { STARTING_MSG } else { NO_GEMS_MSG };
                            if let Some(u) = &udp_opt {
                                send_bedrock_disconnect_over_raknet(u, peer, n, msg).await;
                            }
                            if rg > 0.0 {
                                should_wake = true;
                                break;
                            }
                        }
                    }
                }
            }
        }

        drop(tcp_opt);
        drop(udp_opt);
        if let Ok(mut map) = sleepers_map().lock() {
            map.remove(&port);
        }
        if should_wake {
            println!("[AutoWake] Join request received on port {} -> waking {} ({})", port, slug, email);
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            let q = format!("email={}&slug={}", email, slug);
            let _ = tenant_action(&q, "start");
        }
    });
}

fn ensure_symlink(src: &str, dst: &str) {
    if !std::path::Path::new(dst).exists() && std::path::Path::new(src).exists() {
        let _ = Command::new("ln").args(["-s", src, dst]).status();
    }
}

fn write_optimized_bds_config(dir: &str, name: &str, port: u16, gamemode: &str, max_players: i64) {
    let gm = gamemode.to_ascii_lowercase();
    let portv6 = port.saturating_add(10000);
    let props = format!(
        "server-name={name}\n\
gamemode={gm}\n\
force-gamemode=false\n\
difficulty=normal\n\
allow-cheats=false\n\
max-players={max_players}\n\
online-mode=true\n\
allow-list=false\n\
server-port={port}\n\
server-portv6={portv6}\n\
enable-lan-visibility=false\n\
view-distance=6\n\
tick-distance=4\n\
player-idle-timeout=15\n\
max-threads=2\n\
level-name=Bedrock level\n\
level-seed=\n\
default-player-permission-level=member\n\
texturepack-required=false\n\
content-log-file-enabled=false\n\
compression-threshold=256\n\
compression-algorithm=zlib\n\
server-authoritative-movement=server-auth\n\
emit-server-telemetry=false\n"
    );
    let _ = fs::write(format!("{}/server.properties", dir), props);
    for entry in ["behavior_packs", "definitions", "resource_packs", "profanity_filter.wlist"] {
        ensure_symlink(
            &format!("/opt/zelria-runtimes/bds/{}", entry),
            &format!("{}/{}", dir, entry),
        );
    }
}

fn write_optimized_paper_config(dir: &str, name: &str, port: u16, gamemode: &str, max_players: i64, is_crossplay: bool) {
    let _ = fs::write(format!("{}/eula.txt", dir), "eula=true\n");
    let gm = gamemode.to_ascii_lowercase();
    let props = format!(
        "server-port={port}\n\
motd={name} | zelria.net\n\
max-players={max_players}\n\
gamemode={gm}\n\
difficulty=normal\n\
online-mode=true\n\
view-distance=6\n\
simulation-distance=4\n\
network-compression-threshold=256\n\
spawn-protection=0\n\
sync-chunk-writes=false\n\
max-tick-time=60000\n\
enable-status=true\n\
enable-query=false\n\
allow-flight=true\n"
    );
    let _ = fs::write(format!("{}/server.properties", dir), props);

    let spigot_path = format!("{}/spigot.yml", dir);
    if !std::path::Path::new(&spigot_path).exists() {
        let spigot = "settings:\n\
  bungeecord: false\n\
world-settings:\n\
  default:\n\
    entity-activation-range:\n\
      animals: 12\n\
      monsters: 20\n\
      raiders: 32\n\
      misc: 8\n\
      tick-inactive-villagers: false\n\
    merge-radius:\n\
      item: 4.0\n\
      exp: 6.0\n\
    ticks-per:\n\
      hopper-transfer: 16\n\
      hopper-check: 3\n\
    mob-spawn-range: 4\n";
        let _ = fs::write(&spigot_path, spigot);
    }

    let bukkit_path = format!("{}/bukkit.yml", dir);
    if !std::path::Path::new(&bukkit_path).exists() {
        let bukkit = "spawn-limits:\n\
  monsters: 35\n\
  animals: 6\n\
  water-animals: 3\n\
  water-ambient: 5\n\
  ambient: 1\n\
ticks-per:\n\
  animal-spawns: 400\n\
  monster-spawns: 4\n\
  autosave: 6000\n";
        let _ = fs::write(&bukkit_path, bukkit);
    }

    if is_crossplay {
        let pdir = format!("{}/plugins", dir);
        let _ = fs::create_dir_all(&pdir);
        ensure_symlink(
            "/opt/zelria-runtimes/geyser/Geyser-Spigot.jar",
            &format!("{}/Geyser-Spigot.jar", pdir),
        );
        ensure_symlink(
            "/opt/zelria-runtimes/geyser/floodgate-spigot.jar",
            &format!("{}/floodgate-spigot.jar", pdir),
        );
        let gdir = format!("{}/Geyser-Spigot", pdir);
        let _ = fs::create_dir_all(&gdir);
        let gcfg = format!(
            "bedrock:\n\
  address: 0.0.0.0\n\
  port: {port}\n\
  clone-remote-port: true\n\
  motd1: \"{name}\"\n\
  motd2: \"zelria.net Crossplay\"\n\
  server-name: \"{name}\"\n\
remote:\n\
  address: auto\n\
  port: {port}\n\
  auth-type: floodgate\n\
config-version: 4\n"
        );
        let _ = fs::write(format!("{}/config.yml", gdir), gcfg);
    }
}

fn tenant_action(query: &str, action: &str) -> Result<(), String> {
    let email = query_email(query);
    let slug_q = query_param(query, "slug");
    let tenants = load_tenants();
    let rooms = tenants.get(&email).map(user_rooms_vec).unwrap_or_default();
    let Some(info) = find_room(&rooms, slug_q.as_deref()) else {
        return Err("部屋が見つかりません".to_string());
    };
    let port = info.get("port").and_then(|v| v.as_u64()).unwrap_or(19132) as u16;
    let slug = info.get("slug").and_then(|v| v.as_str()).unwrap_or("srv-19132");
    let name = info.get("name").and_then(|v| v.as_str()).unwrap_or("マイサーバー");
    let software = info.get("software").and_then(|v| v.as_str()).unwrap_or("bedrock_bds");
    let room_gems = info.get("room_gems").and_then(|v| v.as_f64()).unwrap_or(0.0);

    if port == 19132 {
        let _ = Command::new("sudo").args(["systemctl", action, "zelria.service"]).status();
        return Ok(());
    }

    let dir = format!("tenants/{}", slug);
    let abs_dir = format!("/home/sdj/ZelriaEngine/{}", dir);
    let unit = format!("zelria-room-{}", slug);

    if action == "stop" || action == "restart" {
        stop_room_unit(slug);
        if action == "stop" {
            let e_c = email.clone();
            let s_c = slug.to_string();
            let n_c = name.to_string();
            let sw_c = software.to_string();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                arm_sleeper(e_c, s_c, port, n_c, sw_c);
            });
        }
    }
    if action == "start" || action == "restart" {
        disarm_sleeper(port);
        std::thread::sleep(std::time::Duration::from_millis(150));
        let _ = fs::create_dir_all(&dir);
        let log_path = format!("{}/server.log", abs_dir);
        let _ = fs::write(&log_path, format!("[Zelria] Starting {} ({}) on port {}...\n", name, software, port));
        let cmd_in = format!("{}/cmd.in", abs_dir);
        let _ = fs::write(&cmd_in, "");
        let _ = fs::write(format!("{}/idle_since.txt", dir), now_secs().to_string());

        // Read user gem settings (memory boost & auto-renew expired session)
        let now = now_secs();
        let mut gdb = load_gems_db();
        let u = ensure_gem_user(&mut gdb, &email, now);
        let mem_mb = u.get("mem_mb").and_then(|v| v.as_u64()).unwrap_or(512);
        if u.get("expires_at").and_then(|v| v.as_u64()).unwrap_or(0) <= now {
            u["expires_at"] = serde_json::json!(now + 3 * 3600);
        }
        save_gems_db(&gdb);

        // Read per-room options (fallback to global zelria.toml)
        let room_opt: serde_json::Value = fs::read_to_string(format!("{}/options.json", dir))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let opt_raw = fs::read_to_string(CONFIG_PATH).unwrap_or_default();
        let opt_val: toml::Value = toml::from_str(&opt_raw).unwrap_or(toml::Value::Table(Default::default()));
        let max_players = room_opt
            .get("max_players")
            .and_then(|v| v.as_i64())
            .or_else(|| opt_val.get("max_players").and_then(|v| v.as_integer()))
            .unwrap_or(20);
        let gamemode = room_opt
            .get("default_gamemode")
            .and_then(|v| v.as_str())
            .or_else(|| opt_val.get("default_gamemode").and_then(|v| v.as_str()))
            .unwrap_or("Survival");
        let display_name = room_opt
            .get("server_name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(name);

        // Ensure clean unit state before starting
        let _ = Command::new("sudo").args(["systemctl", "reset-failed", &format!("{}.service", unit)]).status();

        match software {
            "bedrock_bds" => {
                write_optimized_bds_config(&dir, display_name, port, gamemode, max_players);
                let mem_max = format!("{}M", mem_mb.max(512));
                let _ = Command::new("sudo")
                    .args([
                        "systemd-run",
                        &format!("--unit={}", unit),
                        "--uid=sdj",
                        "--gid=sdj",
                        &format!("--working-directory={}", abs_dir),
                        "-p", "CPUQuota=50%",
                        "-p", &format!("MemoryMax={}", mem_max),
                        "-p", "MemorySwapMax=512M",
                        "-p", "Nice=5",
                        "-p", &format!("StandardOutput=append:{}", log_path),
                        "-p", &format!("StandardError=append:{}", log_path),
                        "--setenv=LD_LIBRARY_PATH=/opt/zelria-runtimes/bds",
                        "/bin/bash",
                        "-c",
                        &format!("tail -n 0 -f {} | /opt/zelria-runtimes/bds/bedrock_server", cmd_in),
                    ])
                    .status();
            }
            "java_paper" | "crossplay_geyser" => {
                let is_crossplay = software == "crossplay_geyser";
                write_optimized_paper_config(&dir, display_name, port, gamemode, max_players, is_crossplay);
                let xmx = format!("-Xmx{}M", mem_mb.max(512));
                let mem_max = format!("{}M", mem_mb.max(512) + 256);
                let _ = Command::new("sudo")
                    .args([
                        "systemd-run",
                        &format!("--unit={}", unit),
                        "--uid=sdj",
                        "--gid=sdj",
                        &format!("--working-directory={}", abs_dir),
                        "-p", "CPUQuota=60%",
                        "-p", &format!("MemoryMax={}", mem_max),
                        "-p", "MemorySwapMax=768M",
                        "-p", "Nice=5",
                        "-p", &format!("StandardOutput=append:{}", log_path),
                        "-p", &format!("StandardError=append:{}", log_path),
                        "/bin/bash",
                        "-c",
                        &format!(
                            "tail -n 0 -f {} | /usr/bin/java -Xms128M {} -XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=100 -XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC -XX:G1NewSizePercent=25 -XX:G1MaxNewSizePercent=40 -XX:G1HeapRegionSize=4M -XX:G1ReservePercent=15 -XX:InitiatingHeapOccupancyPercent=20 -jar /opt/zelria-runtimes/paper/paper.jar --nogui",
                            cmd_in, xmx
                        ),
                    ])
                    .status();
            }
            _ => {
                let cfg_path = format!("{}/zelria.toml", dir);
                if !std::path::Path::new(&cfg_path).exists() {
                    let raw = fs::read_to_string(CONFIG_PATH).unwrap_or_default();
                    let updated = raw.replace("port = 19132", &format!("port = {}", port));
                    let _ = fs::write(&cfg_path, updated);
                }
                let _ = Command::new("sudo")
                    .args([
                        "systemd-run",
                        &format!("--unit={}", unit),
                        "--uid=sdj",
                        "--gid=sdj",
                        &format!("--working-directory={}", abs_dir),
                        "-p", "CPUQuota=50%",
                        "-p", "MemoryMax=256M",
                        "-p", "Nice=5",
                        "-p", &format!("StandardOutput=append:{}", log_path),
                        "-p", &format!("StandardError=append:{}", log_path),
                        "/home/sdj/ZelriaEngine/target/release/zelria-engine",
                    ])
                    .status();
            }
        }
        ensure_frpc_port(port);
        send_discord_webhook(
            slug,
            "🟢 サーバーが起動しました",
            &format!("{}（`n1.addns.net:{}`）が起動しました。", display_name, port),
            3066993,
        );
    }
    Ok(())
}

fn ensure_frpc_port(port: u16) {
    let frpc_path = "/opt/porttunnel/frpc-mc.toml";
    let Ok(mut cur) = fs::read_to_string(frpc_path) else {
        return;
    };
    let marker = format!("remotePort = {}", port);
    if cur.contains(&marker) {
        return;
    }
    cur.push_str(&format!(
        "\n[[proxies]]\nname = \"mc-{}\"\ntype = \"udp\"\nlocalIP = \"127.0.0.1\"\nlocalPort = {}\nremotePort = {}\n\n[[proxies]]\nname = \"mc-tcp-{}\"\ntype = \"tcp\"\nlocalIP = \"127.0.0.1\"\nlocalPort = {}\nremotePort = {}\n",
        port, port, port, port, port, port
    ));
    if fs::write("/tmp/frpc-mc.toml", &cur).is_ok() {
        let _ = Command::new("sudo").args(["mv", "/tmp/frpc-mc.toml", frpc_path]).status();
        let _ = Command::new("sudo").args(["systemctl", "restart", "frpc-mc.service"]).status();
    }
}

fn list_plugins_json(query: &str) -> String {
    let dir = if let Some(slug) = query_param(query, "slug") {
        if !slug.contains("..") && !slug.contains('/') {
            format!("tenants/{}/plugins", slug)
        } else {
            "plugins".to_string()
        }
    } else {
        "plugins".to_string()
    };
    let mut plugins = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.ends_with(".zel") || name.ends_with(".jar") {
                    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    plugins.push(serde_json::json!({ "name": name, "size": size }));
                }
            }
        }
    }
    serde_json::json!({ "plugins": plugins }).to_string()
}

fn save_autosnap(slug: &str) {
    let src = format!("tenants/{}/world_save.json", slug);
    let dst = format!("tenants/{}/autosnap.zelword", slug);
    if std::path::Path::new(&src).exists() {
        let _ = fs::copy(&src, &dst);
    }
}

fn restore_autosnap_json(query: &str) -> String {
    let email = query_email(query);
    let slug_q = query_param(query, "slug");
    let tenants = load_tenants();
    let rooms = tenants.get(&email).map(user_rooms_vec).unwrap_or_default();
    if let Some(info) = find_room(&rooms, slug_q.as_deref()) {
        let slug = info.get("slug").and_then(|v| v.as_str()).unwrap_or("");
        let src = format!("tenants/{}/autosnap.zelword", slug);
        let dst = format!("tenants/{}/world_save.json", slug);
        if std::path::Path::new(&src).exists() && fs::copy(&src, &dst).is_ok() {
            return r#"{"ok":true,"message":"直前のスリープ前状態へ復元しました（再起動すると反映されます）"}"#.to_string();
        }
        return r#"{"ok":false,"error":"まだ自動スナップショットがありません（無人5分スリープ時に自動作成されます）"}"#.to_string();
    }
    r#"{"ok":false,"error":"部屋が見つかりません"}"#.to_string()
}

fn reset_world_json(query: &str) -> String {
    let email = query_email(query);
    let slug_q = query_param(query, "slug");
    let tenants = load_tenants();
    let rooms = tenants.get(&email).map(user_rooms_vec).unwrap_or_default();
    if let Some(info) = find_room(&rooms, slug_q.as_deref()) {
        let port = info.get("port").and_then(|v| v.as_u64()).unwrap_or(19132) as u16;
        let slug = info.get("slug").and_then(|v| v.as_str()).unwrap_or("srv-19132");
        if port == 19132 {
            let _ = fs::remove_file("world_save.json");
        } else {
            let _ = fs::remove_file(format!("tenants/{}/world_save.json", slug));
            let _ = fs::remove_dir_all(format!("tenants/{}/worlds", slug));
            let _ = fs::remove_dir_all(format!("tenants/{}/world", slug));
            let _ = fs::remove_dir_all(format!("tenants/{}/world_nether", slug));
            let _ = fs::remove_dir_all(format!("tenants/{}/world_the_end", slug));
        }
        return r#"{"ok":true}"#.to_string();
    }
    r#"{"ok":false}"#.to_string()
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn query_email(query: &str) -> String {
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix("email="))
        .unwrap_or("default")
        .trim()
        .to_ascii_lowercase()
}

fn load_gems_db() -> serde_json::Map<String, serde_json::Value> {
    fs::read_to_string("gems.json")
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn save_gems_db(db: &serde_json::Map<String, serde_json::Value>) {
    if let Ok(out) = serde_json::to_string_pretty(db) {
        let _ = fs::write("gems.json", out);
    }
}

fn ensure_gem_user<'a>(db: &'a mut serde_json::Map<String, serde_json::Value>, email: &str, now: u64) -> &'a mut serde_json::Value {
    let day = now / 86400;
    if !db.contains_key(email) {
        db.insert(
            email.to_string(),
            serde_json::json!({
                "gems": 30,
                "last_daily": day,
                "daily_bonus_claimed": true,
                "ad_day": day,
                "ad_count": 0,
                "last_ad": 0,
                "expires_at": now + 3 * 3600,
                "mem_mb": 512,
                "mem_boost_until": 0,
                "backup_slots": 1,
                "grace_days": 7
            }),
        );
    }
    let u = db.get_mut(email).unwrap();
    let last_daily = u.get("last_daily").and_then(|v| v.as_u64()).unwrap_or(0);
    if last_daily < day {
        let cur = u.get("gems").and_then(|v| v.as_u64()).unwrap_or(0);
        u["gems"] = serde_json::json!(cur + 2);
        u["last_daily"] = serde_json::json!(day);
        u["daily_bonus_claimed"] = serde_json::json!(true);
    }
    if u.get("ad_day").and_then(|v| v.as_u64()).unwrap_or(0) < day {
        u["ad_day"] = serde_json::json!(day);
        u["ad_count"] = serde_json::json!(0);
    }
    if u.get("mem_boost_until").and_then(|v| v.as_u64()).unwrap_or(0) <= now {
        u["mem_mb"] = serde_json::json!(512);
    }
    u
}

fn get_gems_json(query: &str) -> String {
    let email = query_email(query);
    let now = now_secs();
    let mut db = load_gems_db();
    let u = ensure_gem_user(&mut db, &email, now).clone();
    save_gems_db(&db);
    serde_json::json!({ "ok": true, "now": now, "user": u }).to_string()
}

fn reward_gems_json(query: &str) -> String {
    let email = query_email(query);
    let is_android = query_param(query, "source").as_deref() == Some("android")
        && query_param(query, "app_key").as_deref() == Some("zelria_admob_2026");
    let reward_amt: u64 = if is_android { 20 } else { 10 };
    let daily_limit: u64 = if is_android { 8 } else { 5 };
    let cooldown: u64 = if is_android { 60 } else { 180 };

    let now = now_secs();
    let mut db = load_gems_db();
    let u = ensure_gem_user(&mut db, &email, now);
    let ad_count = u.get("ad_count").and_then(|v| v.as_u64()).unwrap_or(0);
    let last_ad = u.get("last_ad").and_then(|v| v.as_u64()).unwrap_or(0);
    if email != "play-review@zelria.net" {
        if ad_count >= daily_limit {
            return serde_json::json!({
                "ok": false,
                "error": format!("本日の視聴上限（{}回）に達しました", daily_limit)
            })
            .to_string();
        }
        if now < last_ad + cooldown {
            let wait = (last_ad + cooldown) - now;
            return serde_json::json!({ "ok": false, "error": format!("あと {} 秒後に視聴できます", wait) }).to_string();
        }
    }
    let cur = u.get("gems").and_then(|v| v.as_u64()).unwrap_or(0);
    u["gems"] = serde_json::json!(cur + reward_amt);
    u["ad_count"] = serde_json::json!(ad_count + 1);
    u["last_ad"] = serde_json::json!(now);
    let cloned = u.clone();
    save_gems_db(&db);
    serde_json::json!({ "ok": true, "amount": reward_amt, "user": cloned }).to_string()
}

fn spend_gems_json(query: &str, body: &str) -> String {
    let email = query_email(query);
    let req: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let item = req.get("item").and_then(|v| v.as_str()).unwrap_or("");
    let now = now_secs();
    let mut db = load_gems_db();
    let u = ensure_gem_user(&mut db, &email, now);
    let cur = u.get("gems").and_then(|v| v.as_u64()).unwrap_or(0);
    let base_exp = u.get("expires_at").and_then(|v| v.as_u64()).unwrap_or(now).max(now);

    let (cost, msg) = match item {
        "ext_3h" => {
            u["expires_at"] = serde_json::json!(base_exp + 3 * 3600);
            (0, "稼働時間を +3時間 延長しました")
        }
        "ext_12h" => {
            if cur < 10 { return r#"{"ok":false,"error":"ジェムが足りません（10ジェム必要）"}"#.to_string(); }
            u["gems"] = serde_json::json!(cur - 10);
            u["expires_at"] = serde_json::json!(base_exp + 12 * 3600);
            let base_ao = u.get("always_on_until").and_then(|v| v.as_u64()).unwrap_or(now).max(now);
            u["always_on_until"] = serde_json::json!(base_ao + 12 * 3600);
            (10, "ロング延長（+12時間・無人停止なし）を適用しました")
        }
        "ext_24h" => {
            if cur < 18 { return r#"{"ok":false,"error":"ジェムが足りません（18ジェム必要）"}"#.to_string(); }
            u["gems"] = serde_json::json!(cur - 18);
            u["expires_at"] = serde_json::json!(base_exp + 24 * 3600);
            let base_ao = u.get("always_on_until").and_then(|v| v.as_u64()).unwrap_or(now).max(now);
            u["always_on_until"] = serde_json::json!(base_ao + 24 * 3600);
            (18, "24時間フル稼働パック（無人停止なし）を適用しました")
        }
        "boost_mem" => {
            if cur < 20 { return r#"{"ok":false,"error":"ジェムが足りません（20ジェム必要）"}"#.to_string(); }
            u["gems"] = serde_json::json!(cur - 20);
            u["mem_mb"] = serde_json::json!(768);
            u["mem_boost_until"] = serde_json::json!(now + 24 * 3600);
            (20, "メモリを 768MB に増量しました（24時間）")
        }
        "boost_backup" => {
            let slots = u.get("backup_slots").and_then(|v| v.as_u64()).unwrap_or(1);
            if slots >= 3 { return r#"{"ok":false,"error":"バックアップ枠は最大3枠までです"}"#.to_string(); }
            if cur < 50 { return r#"{"ok":false,"error":"ジェムが足りません（50ジェム必要）"}"#.to_string(); }
            u["gems"] = serde_json::json!(cur - 50);
            u["backup_slots"] = serde_json::json!(slots + 1);
            (50, "バックアップ枠を +1 スロット追加しました")
        }
        "boost_grace" => {
            let grace = u.get("grace_days").and_then(|v| v.as_u64()).unwrap_or(7);
            if grace >= 14 { return r#"{"ok":false,"error":"自動削除猶予は最大14日までです"}"#.to_string(); }
            if cur < 15 { return r#"{"ok":false,"error":"ジェムが足りません（15ジェム必要）"}"#.to_string(); }
            u["gems"] = serde_json::json!(cur - 15);
            u["grace_days"] = serde_json::json!(14);
            (15, "自動削除の猶予を14日間に延長しました")
        }
        _ => return r#"{"ok":false,"error":"不明なメニューです"}"#.to_string(),
    };
    let _ = cost;
    let cloned = u.clone();
    save_gems_db(&db);
    serde_json::json!({ "ok": true, "message": msg, "user": cloned }).to_string()
}

fn tenant_world_paths(query: &str) -> (String, String) {
    let email = query_email(query);
    let slug_q = query_param(query, "slug");
    let tenants = load_tenants();
    let rooms = tenants.get(&email).map(user_rooms_vec).unwrap_or_default();
    if let Some(info) = find_room(&rooms, slug_q.as_deref()) {
        let port = info.get("port").and_then(|v| v.as_u64()).unwrap_or(19132) as u16;
        let slug = info.get("slug").and_then(|v| v.as_str()).unwrap_or("srv-19132");
        if port != 19132 {
            return (format!("tenants/{}/world_save.json", slug), format!("tenants/{}/backups", slug));
        }
    }
    ("world_save.json".to_string(), "backups".to_string())
}

fn list_backups_json(query: &str) -> String {
    let (_, bdir) = tenant_world_paths(query);
    let mut items = Vec::new();
    if let Ok(entries) = fs::read_dir(&bdir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                items.push(serde_json::json!({ "name": name, "size": size }));
            }
        }
    }
    items.sort_by(|a, b| b["name"].as_str().cmp(&a["name"].as_str()));
    serde_json::json!({ "backups": items }).to_string()
}

fn create_backup_json(query: &str) -> String {
    let email = query_email(query);
    let now = now_secs();
    let mut db = load_gems_db();
    let u = ensure_gem_user(&mut db, &email, now);
    let max_slots = u.get("backup_slots").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
    save_gems_db(&db);

    let (wpath, bdir) = tenant_world_paths(query);
    let _ = fs::create_dir_all(&bdir);
    let cur_count = fs::read_dir(&bdir).map(|e| e.count()).unwrap_or(0);
    if cur_count >= max_slots {
        return serde_json::json!({ "ok": false, "error": format!("バックアップ枠（{}枠）がいっぱいです。ジェムショップで枠を追加できます。", max_slots) }).to_string();
    }
    let bname = format!("backup-{}.zelword", now);
    let dest = format!("{}/{}", bdir, bname);
    if std::path::Path::new(&wpath).exists() {
        let _ = fs::copy(&wpath, &dest);
    } else {
        let _ = fs::write(&dest, b"");
    }
    serde_json::json!({ "ok": true, "name": bname }).to_string()
}

fn restore_backup_json(query: &str, body: &str) -> String {
    let email = query_email(query);
    let req: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let name = req.get("name").and_then(|v| v.as_str()).unwrap_or("");
    if name.contains("..") || name.contains('/') || name.is_empty() {
        return r#"{"ok":false,"error":"不正なファイル名です"}"#.to_string();
    }
    let (wpath, bdir) = tenant_world_paths(query);
    let src = format!("{}/{}", bdir, name);
    if fs::copy(&src, &wpath).is_ok() {
        return r#"{"ok":true}"#.to_string();
    }
    r#"{"ok":false,"error":"復元に失敗しました"}"#.to_string()
}

fn upload_backup_gdrive_json(query: &str, body: &str) -> String {
    let email = query_email(query);
    let req: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let name = req.get("name").and_then(|v| v.as_str()).unwrap_or("");
    if name.contains("..") || name.contains('/') || name.is_empty() {
        return r#"{"ok":false,"error":"不正なファイル名です"}"#.to_string();
    }
    let tokens: serde_json::Map<String, serde_json::Value> = fs::read_to_string("drive_tokens.json")
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let Some(token) = tokens.get(&email).and_then(|v| v.as_str()) else {
        return r#"{"ok":false,"error":"Google で再ログインして Drive 連携を許可してください"}"#.to_string();
    };
    let (_, bdir) = tenant_world_paths(query);
    let src = format!("{}/{}", bdir, name);
    if !std::path::Path::new(&src).exists() {
        return r#"{"ok":false,"error":"バックアップファイルが見つかりません"}"#.to_string();
    }
    let meta = serde_json::json!({ "name": name }).to_string();
    let out = Command::new("curl")
        .args([
            "-s", "-X", "POST",
            "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart",
            "-H", &format!("Authorization: Bearer {}", token),
            "-F", &format!("metadata={};type=application/json;charset=UTF-8", meta),
            "-F", &format!("file=@{};type=application/octet-stream", src),
        ])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    let resp: serde_json::Value = serde_json::from_str(&out).unwrap_or_default();
    if resp.get("id").is_some() {
        return r#"{"ok":true}"#.to_string();
    }
    r#"{"ok":false,"error":"Google Drive へのアップロードに失敗しました（再ログインをお試しください）"}"#.to_string()
}

fn render_mc_qr(url: &str) -> String {
    use qrcode::{Color, EcLevel, QrCode};
    let Ok(code) = QrCode::with_error_correction_level(url.as_bytes(), EcLevel::L) else {
        return String::new();
    };
    let w = code.width();
    let pad = 2usize;
    let total = w + pad * 2;
    let is_dark = |x: usize, y: usize| -> bool {
        if x < pad || y < pad || x >= pad + w || y >= pad + w {
            false
        } else {
            code[(x - pad, y - pad)] == Color::Dark
        }
    };
    let mut lines = Vec::with_capacity((total + 1) / 2);
    let mut y = 0;
    while y < total {
        let mut line = String::with_capacity(total * 3);
        for x in 0..total {
            let top_dark = is_dark(x, y);
            let bot_dark = if y + 1 < total { is_dark(x, y + 1) } else { false };
            let ch = match (top_dark, bot_dark) {
                (false, false) => '█', // white top, white bottom
                (false, true) => '▀',  // white top, dark bottom
                (true, false) => '▄',  // dark top, white bottom
                (true, true) => '░',   // U+2591 Light Shade (exact same block-element width as █▀▄!)
            };
            line.push(ch);
        }
        lines.push(line);
        y += 2;
    }
    lines.join("\n")
}

fn load_errors_db() -> serde_json::Map<String, serde_json::Value> {
    fs::read_to_string("errors.json")
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn create_error_event(email: &str, slug: &str, code: &str) -> (String, String) {
    let err_uuid = uuid::Uuid::new_v4().to_string();
    let tenants = load_tenants();
    let rooms = tenants.get(email).map(user_rooms_vec).unwrap_or_default();
    let info = find_room(&rooms, Some(slug));
    let port = info.and_then(|r| r.get("port")).and_then(|v| v.as_u64()).unwrap_or(20000) as u16;
    let name = info.and_then(|r| r.get("name")).and_then(|v| v.as_str()).unwrap_or("マイサーバー");
    let room = 101 + (port % 899);

    let mut db = load_errors_db();
    if db.len() > 500 {
        let keys: Vec<String> = db.keys().take(100).cloned().collect();
        for k in keys {
            db.remove(&k);
        }
    }
    db.insert(
        err_uuid.clone(),
        serde_json::json!({
            "id": err_uuid,
            "code": code,
            "email": email,
            "slug": slug,
            "port": port,
            "room": room,
            "name": name,
            "created_at": now_secs(),
        }),
    );
    if let Ok(out) = serde_json::to_string_pretty(&db) {
        let _ = fs::write("errors.json", out);
    }

    let url = format!("https://error.zelria.net/{}/", err_uuid);
    let header = if code == "SERVER_STARTING" {
        "サーバー起動中です。もう一度試してください。\nThe server is starting up. Please try again."
    } else {
        "この部屋のジェム残高が 0 です。\nNo room gems remaining. Deposit at zelria.net."
    };
    let mc_message = format!("{}\n\n詳細 / Details:\n{}", header, url);
    (err_uuid, mc_message)
}

fn create_error_event_json(query: &str) -> String {
    let email = query_email(query);
    let slug = query_param(query, "slug").unwrap_or_else(|| "srv-20000".to_string());
    let code = query_param(query, "code").unwrap_or_else(|| "SERVER_STARTING".to_string());
    let (id, mc_message) = create_error_event(&email, &slug, &code);
    serde_json::json!({
        "ok": true,
        "id": id,
        "url": format!("https://error.zelria.net/{}/", id),
        "mc_message": mc_message,
    })
    .to_string()
}

fn error_status_json(id: &str) -> String {
    let id_lo = id.to_ascii_lowercase();
    let db = load_errors_db();
    let Some(ev) = db.get(&id_lo) else {
        return r#"{"exists":false}"#.to_string();
    };
    let port = ev.get("port").and_then(|v| v.as_u64()).unwrap_or(20000) as u16;
    let slug = ev.get("slug").and_then(|v| v.as_str()).unwrap_or("");
    let online = is_tenant_online(port, slug);
    serde_json::json!({
        "exists": true,
        "online": online,
        "code": ev.get("code").and_then(|v| v.as_str()).unwrap_or("SERVER_STARTING"),
    })
    .to_string()
}

fn error_detail_html(id: &str) -> String {
    let id = &id.to_ascii_lowercase();
    if id.is_empty() {
        return legal_page(
            "エラー詳細照会 (error.zelria.net)",
            r#"<p>マインクラフトの切断画面に表示された URL（<code>https://error.zelria.net/UUID/</code>）または QR コードからアクセスすると、リアルタイムの起動状況と対処方法を確認できます。</p>
<p><a href="https://zelria.net/panel">管理パネルを開く →</a></p>"#,
        );
    }
    let db = load_errors_db();
    let Some(ev) = db.get(id) else {
        return legal_page(
            "エラー情報が見つかりません",
            &format!(
                r#"<p>エラーID <code>{}</code> は存在しないか、有効期限が切れています。</p>
<p><a href="https://zelria.net/panel">zelria.net 管理パネルへ →</a></p>"#,
                id
            ),
        );
    };
    let code = ev.get("code").and_then(|v| v.as_str()).unwrap_or("SERVER_STARTING");
    let room = ev.get("room").and_then(|v| v.as_u64()).unwrap_or(101);
    let name = ev.get("name").and_then(|v| v.as_str()).unwrap_or("マイサーバー");
    let port = ev.get("port").and_then(|v| v.as_u64()).unwrap_or(20000) as u16;
    let slug = ev.get("slug").and_then(|v| v.as_str()).unwrap_or("");
    let online = is_tenant_online(port, slug);

    let (badge_bg, title_ja, title_en, desc) = if code == "SERVER_STARTING" {
        (
            "#f39c12",
            "サーバー起動中です。もう一度試してください。",
            "The server is starting up. Please try again.",
            "参加リクエストを受け取り、スリープ中だったサーバーを自動起動しています。通常 5〜15 秒で起動が完了します。",
        )
    } else {
        (
            "#e74c3c",
            "この部屋のジェム残高が 0 です",
            "No room gems remaining",
            "この部屋のジェムタンクが空になっているため、自動起動が停止しています。管理パネルから部屋にジェムを投入すると、マイクラから参加するだけで自動起動できるようになります。",
        )
    };
    let init_status = if online {
        r#"<p id="live-st" class="st ok">起動完了 — 今すぐ接続できます</p>"#
    } else if code == "SERVER_STARTING" {
        r#"<p id="live-st" class="st wait">起動中…</p>"#
    } else {
        r#"<p id="live-st" class="st err">ジェム不足</p>"#
    };

    format!(
        r##"<!DOCTYPE html>
<html lang="ja">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width,initial-scale=1.0">
  <title>{code} | error.zelria.net</title>
  <style>
    body {{ font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif; background: #fff; color: #111; margin: 0; padding: 48px 24px; line-height: 1.7; }}
    main {{ max-width: 480px; margin: 0 auto; }}
    .code {{ font-family: monospace; font-size: 13px; color: #666; }}
    h1 {{ font-size: 20px; font-weight: 700; margin: 8px 0 4px; }}
    .en {{ font-size: 13px; color: #666; margin: 0 0 20px; }}
    .st {{ font-size: 14px; font-weight: 700; margin: 0 0 20px; }}
    .st.ok {{ color: #16a34a; }}
    .st.wait {{ color: #b45309; }}
    .st.err {{ color: #dc2626; }}
    hr {{ border: 0; border-top: 1px solid #e5e7eb; margin: 20px 0; }}
    .meta {{ font-size: 13px; color: #555; }}
    .meta div {{ margin: 4px 0; }}
    a {{ color: #111; font-size: 14px; font-weight: 600; }}
  </style>
</head>
<body>
  <main>
    <div class="code">{code} · {id}</div>
    <h1>{title_ja}</h1>
    <p class="en">{title_en}</p>
    {init_status}
    <p style="font-size:14px;color:#333;margin:0">{desc}</p>
    <hr>
    <div class="meta">
      <div>{name}（{room}号室）</div>
      <div><code>n1.addns.net:{port}</code></div>
    </div>
    <p style="margin-top:24px"><a href="https://zelria.net/panel">管理パネルを開く →</a></p>
  </main>
  <script>
    setInterval(async () => {{
      try {{
        const d = await (await fetch('/api/error-status/{id}', {{ cache: 'no-store' }})).json();
        if (d.online) {{
          const el = document.getElementById('live-st');
          el.className = 'st ok';
          el.textContent = '起動完了 — 今すぐ接続できます';
        }}
      }} catch (_) {{}}
    }}, 3000);
  </script>
</body>
</html>"##
    )
}

fn legal_page(title: &str, content: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html lang="ja"><head><meta charset="UTF-8"><meta name="viewport" content="width=device-width,initial-scale=1.0"><title>{title} | zelria.net</title><meta name="description" content="{title} — zelria.net（無料・低遅延の日本発 Minecraft サーバーホスティング＆ガイド）"><script async src="https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js?client=ca-pub-2770247932482616" crossorigin="anonymous"></script><style>body{{font-family:'Lato',-apple-system,BlinkMacSystemFont,'Hiragino Kaku Gothic ProN',sans-serif;background:#ecf0f1;color:#2c3e50;margin:0;line-height:1.85}}header{{background:#2c3e50;color:#fff;height:62px;display:flex;align-items:center;padding:0 28px;font-weight:900;font-size:20px}}header a{{color:#fff;text-decoration:none}}header span{{color:#2ecc71}}header nav{{margin-left:auto;font-size:14px;display:flex;gap:18px;align-items:center}}header nav a:hover{{color:#2ecc71}}main{{max-width:840px;margin:32px auto;background:#fff;padding:40px;border-radius:6px;box-shadow:0 2px 8px rgba(0,0,0,.07)}}@media(max-width:640px){{main{{margin:16px;padding:24px}}}}h1{{font-size:25px;margin:0 0 18px;line-height:1.4}}h2{{font-size:19px;margin:34px 0 12px;padding-left:12px;border-left:4px solid #27ae60}}h3{{font-size:16px;margin:22px 0 8px;color:#34495e}}a{{color:#27ae60}}figure{{margin:22px 0;background:#f8fafc;border:1px solid #e2e8f0;border-radius:6px;padding:16px;text-align:center}}figcaption{{font-size:12px;color:#64748b;margin-top:8px}}table{{width:100%;border-collapse:collapse;margin:18px 0;font-size:14px}}th,td{{border:1px solid #e2e8f0;padding:10px 12px;text-align:left}}th{{background:#f1f5f9}}.tip{{background:#ecfdf5;border-left:4px solid #10b981;padding:14px 16px;border-radius:4px;margin:18px 0;font-size:14px}}.grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:18px;margin-top:20px}}.gcard{{border:1px solid #e2e8f0;border-radius:6px;overflow:hidden;background:#fff;display:block;text-decoration:none;color:inherit}}.gcard:hover{{box-shadow:0 4px 12px rgba(0,0,0,.08)}}.gcard-body{{padding:16px}}.gcard-body h3{{margin:0 0 8px;font-size:16px;color:#2c3e50}}.gcard-body p{{margin:0;font-size:13px;color:#64748b}}footer{{background:#2c3e50;color:#bdc3c7;text-align:center;padding:28px 20px;font-size:13px;margin-top:48px}}footer a{{color:#ecf0f1;margin:0 10px;text-decoration:none}}</style></head><body><header><a href="/">zelria<span>.net</span></a><nav><a href="/guides">ガイド記事</a><a href="/about">運営者情報</a><a href="/contact">お問い合わせ</a><a href="/panel" style="background:#27ae60;padding:6px 14px;border-radius:4px">管理パネル</a></nav></header><main><h1>{title}</h1>{content}<p style="margin-top:36px;padding-top:18px;border-top:1px solid #e2e8f0"><a href="/guides">← ガイド記事一覧へ</a>　|　<a href="/">トップページへ戻る</a></p></main><footer><div style="margin-bottom:8px"><a href="/guides">ガイド記事</a><a href="/about">運営者情報</a><a href="/privacy">プライバシーポリシー</a><a href="/terms">利用規約</a><a href="/contact">お問い合わせ</a></div><div>&copy; 2026 zelria.net — Not an official Minecraft product.</div></footer></body></html>"#
    )
}

fn sitemap_xml() -> String {
    let urls = [
        "https://zelria.net/",
        "https://zelria.net/guides",
        "https://zelria.net/guides/bedrock-connect",
        "https://zelria.net/guides/java-vs-bedrock",
        "https://zelria.net/guides/server-optimization",
        "https://zelria.net/guides/world-backup-guide",
        "https://zelria.net/guides/multiplayer-troubleshoot",
        "https://zelria.net/guides/lag-reduction",
        "https://zelria.net/guides/anti-griefing",
        "https://zelria.net/guides/beginner-multiplayer",
        "https://zelria.net/about",
        "https://zelria.net/privacy",
        "https://zelria.net/terms",
        "https://zelria.net/contact",
    ];
    let mut xml = String::from(r#"<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#);
    for u in urls {
        xml.push_str(&format!("<url><loc>{}</loc><lastmod>2026-12-15</lastmod></url>", u));
    }
    xml.push_str("</urlset>");
    xml
}

fn submit_contact_json(body: &str) -> String {
    let Ok(req) = serde_json::from_str::<serde_json::Value>(body) else {
        return r#"{"ok":false,"error":"入力内容を読み取れませんでした"}"#.to_string();
    };
    let name = req.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
    let email = req.get("email").and_then(|v| v.as_str()).unwrap_or("").trim();
    let msg = req.get("message").and_then(|v| v.as_str()).unwrap_or("").trim();
    if name.is_empty() || !email.contains('@') || msg.len() < 5 {
        return r#"{"ok":false,"error":"お名前・メールアドレス・お問い合わせ内容（5文字以上）をご入力ください"}"#.to_string();
    }
    let mut list: Vec<serde_json::Value> = fs::read_to_string("inquiries.json")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    list.push(serde_json::json!({
        "name": name,
        "email": email,
        "message": msg,
        "created_at": now_secs(),
    }));
    if let Ok(out) = serde_json::to_string_pretty(&list) {
        let _ = fs::write("inquiries.json", out);
    }
    r#"{"ok":true}"#.to_string()
}

fn about_html() -> String {
    legal_page(
        "運営者情報・zelria.net について",
        r#"<p><strong>zelria.net</strong> は、日本国内のプレイヤーが低遅延かつ手軽に Minecraft（マインクラフト）のマルチプレイサーバーを運用できるように開発・運営されている無料サーバーホスティングおよび技術ガイドサイトです。</p>
<h2>運営方針とサービスの特徴</h2>
<p>従来の無料マイクラサーバーホスティングの多くは欧米にデータセンターが置かれており、日本から接続すると 180〜250ms 以上の遅延が発生しやすい課題がありました。zelria.net では日本国内の最適化されたノードを採用し、統合版（公式 BDS）・Java版（Paper）・クロスプレイ（GeyserMC）のすべてをブラウザから数分で構築できる環境を提供しています。</p>
<ul>
  <li><strong>省電力・高密度設計（Scale-to-Zero）</strong>：プレイヤーが接続していない間は自動でスリープ待機に移行し、参加リクエストを受けた瞬間にサーバーを起動することで、限られたハードウェア資源を多くのユーザーで安定共有しています。</li>
  <li><strong>データの安全性</strong>：Google Drive 連携による `.zelword` バックアップ機能を備え、利用者が自身のクラウドストレージへワールドデータを保管できます。</li>
  <li><strong>初心者向けの日本語解説</strong>：ポート開放不要での接続手順や、サーバー軽量化・トラブル対処に関するオリジナルガイド記事を継続的に発信しています。</li>
</ul>
<h2>運営情報</h2>
<table>
  <tr><th>サイト名</th><td>zelria.net（ゼルリア・ネット）</td></tr>
  <tr><th>運営者</th><td>zelria.net 管理チーム（個人運営）</td></tr>
  <tr><th>主な提供内容</th><td>無料 Minecraft サーバーホスティング、マルチプレイ接続・最適化ガイドの執筆・公開</td></tr>
  <tr><th>お問い合わせ</th><td><a href="/contact">お問い合わせフォーム</a> よりご連絡ください</td></tr>
</table>
<h2>免責・著作権に関する表記</h2>
<p>当サイトは Minecraft の非公式コミュニティサービスであり、Mojang AB および Microsoft Corporation による承認・提携を受けたものではありません。記載されている製品名・サービス名は各社の商標または登録商標です。</p>"#,
    )
}

fn is_admin_query(query: &str) -> bool {
    let admin = query_param(query, "admin").unwrap_or_default().to_ascii_lowercase();
    let allowed = std::env::var("ADMIN_EMAIL").unwrap_or_else(|_| "245n2d@gmail.com,jaian@singer.com".to_string());
    !admin.is_empty() && allowed.split(',').any(|a| a.trim().to_ascii_lowercase() == admin)
}

fn admin_overview_json() -> String {
    let load = fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| s.split_whitespace().next().map(|v| v.to_string()))
        .unwrap_or_else(|| "0.00".to_string());
    let free_out = Command::new("free")
        .args(["-h"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    let mut mem_used = "--".to_string();
    let mut swap_used = "--".to_string();
    for line in free_out.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.first() == Some(&"Mem:") && parts.len() >= 3 {
            mem_used = format!("{} / {}", parts[2], parts[1]);
        } else if parts.first() == Some(&"Swap:") && parts.len() >= 3 {
            swap_used = format!("{} / {}", parts[2], parts[1]);
        }
    }
    let df_out = Command::new("df")
        .args(["-BG", "--output=avail", "/"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    let disk_avail = df_out.lines().nth(1).unwrap_or("--").trim().to_string();

    let tenants = load_tenants();
    let mut rooms = Vec::new();
    for (email, val) in &tenants {
        for r in user_rooms_vec(val) {
            rooms.push(enrich_room(email, &r));
        }
    }

    let gems_db = load_gems_db();
    let mut users_set: Vec<String> = fs::read_to_string("users.json")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    for k in gems_db.keys() {
        if !users_set.contains(k) {
            users_set.push(k.clone());
        }
    }
    let users: Vec<serde_json::Value> = users_set
        .iter()
        .map(|email| {
            let u = gems_db.get(email);
            serde_json::json!({
                "email": email,
                "gems": u.and_then(|v| v.get("gems")).and_then(|v| v.as_u64()).unwrap_or(0),
                "ad_count": u.and_then(|v| v.get("ad_count")).and_then(|v| v.as_u64()).unwrap_or(0),
                "mem_mb": u.and_then(|v| v.get("mem_mb")).and_then(|v| v.as_u64()).unwrap_or(512),
            })
        })
        .collect();

    let mut tickets = load_tickets_db();
    tickets.sort_by(|a, b| {
        let ta = a.get("updated_at").and_then(|v| v.as_u64()).unwrap_or(0);
        let tb = b.get("updated_at").and_then(|v| v.as_u64()).unwrap_or(0);
        tb.cmp(&ta)
    });

    let mut inquiries: Vec<serde_json::Value> = fs::read_to_string("inquiries.json")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    inquiries.reverse();

    serde_json::json!({
        "ok": true,
        "node": {
            "cpu_load": load,
            "mem_used": mem_used,
            "swap_used": swap_used,
            "disk_avail": disk_avail,
        },
        "rooms": rooms,
        "users": users,
        "tickets": tickets,
        "inquiries": inquiries,
    })
    .to_string()
}

fn admin_grant_gems_json(body: &str) -> String {
    let Ok(req) = serde_json::from_str::<serde_json::Value>(body) else {
        return r#"{"ok":false}"#.to_string();
    };
    let email = req.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_ascii_lowercase();
    let delta = req.get("delta").and_then(|v| v.as_i64()).unwrap_or(0);
    if email.is_empty() {
        return r#"{"ok":false}"#.to_string();
    }
    let now = now_secs();
    let mut db = load_gems_db();
    let u = ensure_gem_user(&mut db, &email, now);
    let cur = u.get("gems").and_then(|v| v.as_i64()).unwrap_or(0);
    u["gems"] = serde_json::json!((cur + delta).max(0));
    save_gems_db(&db);
    r#"{"ok":true}"#.to_string()
}

fn admin_close_ticket_json(query: &str) -> String {
    let Some(tid) = query_param(query, "id") else {
        return r#"{"ok":false}"#.to_string();
    };
    let mut list = load_tickets_db();
    for t in &mut list {
        if t.get("id").and_then(|v| v.as_str()) == Some(tid.as_str()) {
            t["status"] = serde_json::json!("closed");
            t["updated_at"] = serde_json::json!(now_secs());
            save_tickets_db(&list);
            return r#"{"ok":true}"#.to_string();
        }
    }
    r#"{"ok":false}"#.to_string()
}

fn load_tickets_db() -> Vec<serde_json::Value> {
    fs::read_to_string("tickets.json")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_tickets_db(list: &[serde_json::Value]) {
    if let Ok(out) = serde_json::to_string_pretty(list) {
        let _ = fs::write("tickets.json", out);
    }
}

fn list_tickets_json(query: &str) -> String {
    let email = query_email(query);
    let mut tickets: Vec<serde_json::Value> = load_tickets_db()
        .into_iter()
        .filter(|t| t.get("email").and_then(|v| v.as_str()) == Some(email.as_str()))
        .collect();
    tickets.sort_by(|a, b| {
        let ta = a.get("updated_at").and_then(|v| v.as_u64()).unwrap_or(0);
        let tb = b.get("updated_at").and_then(|v| v.as_u64()).unwrap_or(0);
        tb.cmp(&ta)
    });
    serde_json::json!({ "ok": true, "tickets": tickets }).to_string()
}

fn create_ticket_json(query: &str, body: &str) -> String {
    let email = query_email(query);
    let Ok(req) = serde_json::from_str::<serde_json::Value>(body) else {
        return r#"{"ok":false,"error":"invalid json"}"#.to_string();
    };
    let subject = req.get("subject").and_then(|v| v.as_str()).unwrap_or("").trim();
    let category = req.get("category").and_then(|v| v.as_str()).unwrap_or("その他").trim();
    let room = req.get("room").and_then(|v| v.as_str()).unwrap_or("").trim();
    let message = req.get("message").and_then(|v| v.as_str()).unwrap_or("").trim();
    if subject.is_empty() || message.is_empty() {
        return r#"{"ok":false,"error":"件名とお問い合わせ内容を入力してください"}"#.to_string();
    }
    let now = now_secs();
    let tid = format!("TKT-{}", &uuid::Uuid::new_v4().simple().to_string()[..6].to_ascii_uppercase());
    let ticket = serde_json::json!({
        "id": tid,
        "email": email,
        "subject": subject,
        "category": category,
        "room": room,
        "status": "open",
        "created_at": now,
        "updated_at": now,
        "messages": [
            { "sender": "user", "text": message, "at": now },
            { "sender": "support", "text": format!("チケット {} を受け付けました。zelria.net サポートチームが確認のうえ返信いたします。", tid), "at": now }
        ]
    });
    let mut list = load_tickets_db();
    list.push(ticket.clone());
    save_tickets_db(&list);
    serde_json::json!({ "ok": true, "ticket": ticket }).to_string()
}

fn reply_ticket_json(query: &str, body: &str) -> String {
    let email = query_email(query);
    let Some(tid) = query_param(query, "id") else {
        return r#"{"ok":false,"error":"チケットIDが必要です"}"#.to_string();
    };
    let Ok(req) = serde_json::from_str::<serde_json::Value>(body) else {
        return r#"{"ok":false,"error":"invalid json"}"#.to_string();
    };
    let message = req.get("message").and_then(|v| v.as_str()).unwrap_or("").trim();
    if message.is_empty() {
        return r#"{"ok":false,"error":"メッセージを入力してください"}"#.to_string();
    }
    let sender = req.get("sender").and_then(|v| v.as_str()).unwrap_or("user");
    let now = now_secs();
    let mut list = load_tickets_db();
    for t in &mut list {
        if t.get("id").and_then(|v| v.as_str()) == Some(tid.as_str())
            && (t.get("email").and_then(|v| v.as_str()) == Some(email.as_str()) || sender == "support")
        {
            if let Some(arr) = t.get_mut("messages").and_then(|v| v.as_array_mut()) {
                arr.push(serde_json::json!({ "sender": sender, "text": message, "at": now }));
            }
            t["updated_at"] = serde_json::json!(now);
            t["status"] = serde_json::json!(if sender == "support" { "answered" } else { "open" });
            let cloned = t.clone();
            save_tickets_db(&list);
            return serde_json::json!({ "ok": true, "ticket": cloned }).to_string();
        }
    }
    r#"{"ok":false,"error":"チケットが見つかりません"}"#.to_string()
}

fn close_ticket_json(query: &str) -> String {
    let email = query_email(query);
    let Some(tid) = query_param(query, "id") else {
        return r#"{"ok":false}"#.to_string();
    };
    let mut list = load_tickets_db();
    for t in &mut list {
        if t.get("id").and_then(|v| v.as_str()) == Some(tid.as_str())
            && t.get("email").and_then(|v| v.as_str()) == Some(email.as_str())
        {
            t["status"] = serde_json::json!("closed");
            t["updated_at"] = serde_json::json!(now_secs());
            save_tickets_db(&list);
            return r#"{"ok":true}"#.to_string();
        }
    }
    r#"{"ok":false}"#.to_string()
}

fn verify_google_id_token_json(body: &str) -> String {
    let Ok(req) = serde_json::from_str::<serde_json::Value>(body) else {
        return r#"{"ok":false,"error":"invalid json"}"#.to_string();
    };
    let id_token = req.get("id_token").and_then(|v| v.as_str()).unwrap_or("").trim();
    if id_token.is_empty() {
        return r#"{"ok":false,"error":"missing id_token"}"#.to_string();
    }
    let out = Command::new("curl")
        .args(["-s", &format!("https://oauth2.googleapis.com/tokeninfo?id_token={}", id_token)])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    let info: serde_json::Value = serde_json::from_str(&out).unwrap_or_default();
    let email = info
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if email.is_empty() {
        return r#"{"ok":false,"error":"Google ID トークンの検証に失敗しました"}"#.to_string();
    }
    let mut users: Vec<String> = fs::read_to_string("users.json")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if !users.contains(&email) {
        users.push(email.clone());
        if let Ok(uout) = serde_json::to_string_pretty(&users) {
            let _ = fs::write("users.json", uout);
        }
    }
    serde_json::json!({ "ok": true, "email": email }).to_string()
}

fn register_email_json(body: &str) -> String {
    let Ok(req) = serde_json::from_str::<serde_json::Value>(body) else {
        return r#"{"ok":false,"error":"invalid json"}"#.to_string();
    };
    let email = req
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !email.contains('@') || !email.contains('.') || email.len() < 5 {
        return r#"{"ok":false,"error":"正しいメールアドレスを入力してください"}"#.to_string();
    }
    let path = "users.json";
    let mut users: Vec<String> = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if !users.contains(&email) {
        users.push(email.clone());
        if let Ok(out) = serde_json::to_string_pretty(&users) {
            let _ = fs::write(path, out);
        }
    }
    serde_json::json!({ "ok": true, "email": email }).to_string()
}

fn privacy_html() -> String {
    legal_page(
        "プライバシーポリシー",
        r#"<p>zelria.net（運営者：zelria.net 管理チーム）は、利用者の個人情報を適切に取り扱うため、以下の通りプライバシーポリシーを定めます。</p>
<h2>1. 個人情報の取得と利用目的</h2>
<p>当サイトでは、サーバー管理パネルの利用登録（Google アカウント認証を含む）およびお問い合わせフォームの送信時に、メールアドレス・お名前等の情報を取得します。取得した情報は、アカウント識別、サーバーの提供・維持管理、およびお問い合わせへの回答にのみ利用し、法令に基づく場合を除き第三者へ提供することはありません。</p>
<h2>2. Google Drive 連携機能について</h2>
<p>当サイトのバックアップ機能において利用者が明示的に Google Drive 連携を許可した場合、当サイトが作成したバックアップファイル（.zelword）を保存する目的でのみ限定的な権限（<code>drive.file</code>）を使用します。利用者のドライブ内の他のファイルへアクセスすることはありません。</p>
<h2>3. 広告の配信について</h2>
<p>当サイトでは、第三者配信の広告サービス（Google AdSense および Google Ad Manager）を利用する場合があります。広告配信事業者は、利用者の興味に応じた商品やサービスの広告を表示するため、当サイトや他サイトへのアクセスに関する情報「Cookie」（氏名、住所、メールアドレス、電話番号は含まれません）を使用することがあります。</p>
<p>パーソナライズ広告は <a href="https://adssettings.google.com/authenticated" target="_blank" rel="noopener">Google の広告設定</a> から無効にできます。Cookie の無効化および Google におけるデータ利用の詳細は、<a href="https://policies.google.com/technologies/ads?hl=ja" target="_blank" rel="noopener">Google のポリシーと規約</a> をご確認ください。</p>
<h2>4. アクセスログおよびセキュリティ</h2>
<p>当サイトでは、不正アクセス防止およびサーバー安定運用のため、アクセス日時・接続元 IP アドレス・エラーログ等を記録しています。これらの情報は障害対応および不正利用対策の目的でのみ使用します。</p>
<h2>5. 免責事項・ポリシーの変更</h2>
<p>当サイトからリンクやバナー等によって他のサイトに移動された場合、移動先サイトで提供される情報やサービスについて一切の責任を負いません。本ポリシーの内容は、法令の改正やサービス内容の変更に応じて予告なく改定されることがあります。</p>
<p style="font-size:13px;color:#64748b;margin-top:24px">制定日：2026年12月13日 / 最終改定日：2026年12月15日</p>"#,
    )
}

fn terms_html() -> String {
    legal_page(
        "利用規約",
        r#"<p>本規約は、zelria.net（以下「当サイト」）が提供する Minecraft サーバーホスティングサービスおよび関連コンテンツの利用条件を定めるものです。利用者は本規約に同意の上、当サイトを利用するものとします。</p>
<h2>1. 禁止事項</h2>
<ul>
  <li>法令または公序良俗に反する行為</li>
  <li>サーバーやネットワークに過度な負荷をかける行為（DoS 攻撃、意図的なチャンク負荷・ラグマシン生成等）</li>
  <li>不正アクセス、アカウントの不正利用、チートツールやマルウェアの配布</li>
  <li>他の利用者や第三者の権利・プライバシーを侵害する行為</li>
</ul>
<h2>2. データの管理とバックアップ</h2>
<p>当サイトは、サーバーの安定稼働に努めますが、障害・メンテナンス・一定期間の利用停止等によるワールドデータの消失について保証するものではありません。重要なワールドデータは、管理パネルのバックアップ機能や Google Drive 連携を利用して利用者ご自身で定期的に保存してください。</p>
<h2>3. サービスの変更・停止</h2>
<p>当サイトは、事前の通知なくサービス内容の変更、メンテナンス、または提供の中断・終了を行うことがあります。</p>
<h2>4. 公式との関係について</h2>
<p>当サービスは非公式のコミュニティホスティングサービスであり、Mojang AB および Microsoft Corporation とは一切関係ありません。</p>"#,
    )
}

fn delete_account_html() -> String {
    legal_page(
        "アカウントおよびデータの削除リクエスト",
        r#"<p>zelria.net（および Zelria Android アプリ）のアカウントと、それに紐づくすべてのサーバーデータの削除をリクエストできます。</p>
<h2>削除されるデータ</h2>
<ul>
  <li>アカウント情報（メールアドレス、Google 認証連携トークン）</li>
  <li>作成したすべてのサーバー（部屋）設定・ワールドデータ・自動スナップショット</li>
  <li>保有ジェム残高およびサポートチケット履歴</li>
</ul>
<p>※ 削除を実行すると元に戻すことはできません。必要なワールドデータは事前に Google Drive 等へバックアップしてください。</p>
<form id="delform" style="display:grid;gap:12px;margin-top:20px;max-width:460px">
  <div>
    <label style="display:block;font-weight:700;font-size:14px;margin-bottom:5px">削除するアカウントのメールアドレス</label>
    <input id="del-email" type="email" required placeholder="example@gmail.com" style="width:100%;padding:10px 12px;border:1px solid #cbd5e1;border-radius:5px;font-size:14px;box-sizing:border-box">
  </div>
  <div>
    <button type="submit" style="background:#e74c3c;color:#fff;border:0;padding:12px 24px;border-radius:5px;font-size:14px;font-weight:700;cursor:pointer">アカウント削除を確定する</button>
  </div>
  <div id="del-status" style="font-size:14px;font-weight:700"></div>
</form>
<script>
document.getElementById('delform').onsubmit = async (e) => {
  e.preventDefault();
  const email = document.getElementById('del-email').value.trim();
  if (!confirm(email + ' のアカウントとすべてのデータを完全に削除しますか？')) return;
  const st = document.getElementById('del-status');
  st.style.color = '#64748b';
  st.textContent = '削除処理を実行しています…';
  try {
    const r = await fetch('/api/delete-account', { method: 'POST', body: JSON.stringify({ email }) });
    const d = await r.json();
    if (d.ok) {
      st.style.color = '#16a34a';
      st.textContent = 'アカウントおよび関連データをすべて削除しました。';
      e.target.reset();
    } else {
      st.style.color = '#dc2626';
      st.textContent = d.error || '削除できませんでした。';
    }
  } catch (_) {
    st.style.color = '#dc2626';
    st.textContent = '通信エラーが発生しました。';
  }
};
</script>"#,
    )
}

fn delete_account_json(body: &str) -> String {
    let Ok(req) = serde_json::from_str::<serde_json::Value>(body) else {
        return r#"{"ok":false,"error":"invalid json"}"#.to_string();
    };
    let email = req.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_ascii_lowercase();
    if email.is_empty() || !email.contains('@') {
        return r#"{"ok":false,"error":"正しいメールアドレスを入力してください"}"#.to_string();
    }

    let mut tenants = load_tenants();
    if let Some(val) = tenants.remove(&email) {
        for r in user_rooms_vec(&val) {
            if let Some(slug) = r.get("slug").and_then(|v| v.as_str()) {
                if let Some(p) = r.get("port").and_then(|v| v.as_u64()) {
                    disarm_sleeper(p as u16);
                }
                stop_room_unit(slug);
                let _ = fs::remove_dir_all(format!("tenants/{}", slug));
            }
        }
        if let Ok(out) = serde_json::to_string_pretty(&tenants) {
            let _ = fs::write("tenants.json", out);
        }
    }

    let mut users: Vec<String> = fs::read_to_string("users.json")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    users.retain(|u| u != &email);
    if let Ok(out) = serde_json::to_string_pretty(&users) {
        let _ = fs::write("users.json", out);
    }

    let mut gdb = load_gems_db();
    gdb.remove(&email);
    save_gems_db(&gdb);

    let mut tokens: serde_json::Map<String, serde_json::Value> = fs::read_to_string("drive_tokens.json")
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    tokens.remove(&email);
    if let Ok(out) = serde_json::to_string_pretty(&tokens) {
        let _ = fs::write("drive_tokens.json", out);
    }

    let mut tickets = load_tickets_db();
    tickets.retain(|t| t.get("email").and_then(|v| v.as_str()) != Some(email.as_str()));
    save_tickets_db(&tickets);

    r#"{"ok":true}"#.to_string()
}

fn contact_html() -> String {
    legal_page(
        "お問い合わせ",
        r#"<p>zelria.net に関するご質問、不具合のご報告、著作権・削除に関するご連絡などは、下記のお問い合わせフォームよりお送りください。内容を確認のうえ、通常 2〜3 営業日以内に返信いたします。</p>
<form id="cform" style="display:grid;gap:14px;margin-top:20px;max-width:560px">
  <div>
    <label style="display:block;font-weight:700;font-size:14px;margin-bottom:5px">お名前（ニックネーム可）</label>
    <input id="c-name" required style="width:100%;padding:10px 12px;border:1px solid #cbd5e1;border-radius:5px;font-size:14px;box-sizing:border-box">
  </div>
  <div>
    <label style="display:block;font-weight:700;font-size:14px;margin-bottom:5px">返信用メールアドレス</label>
    <input id="c-email" type="email" required style="width:100%;padding:10px 12px;border:1px solid #cbd5e1;border-radius:5px;font-size:14px;box-sizing:border-box">
  </div>
  <div>
    <label style="display:block;font-weight:700;font-size:14px;margin-bottom:5px">お問い合わせ内容</label>
    <textarea id="c-msg" rows="5" required style="width:100%;padding:10px 12px;border:1px solid #cbd5e1;border-radius:5px;font-size:14px;box-sizing:border-box;font-family:inherit"></textarea>
  </div>
  <div>
    <button type="submit" style="background:#27ae60;color:#fff;border:0;padding:12px 28px;border-radius:5px;font-size:15px;font-weight:700;cursor:pointer">送信する</button>
  </div>
  <div id="c-status" style="font-size:14px;font-weight:700"></div>
</form>
<script>
document.getElementById('cform').onsubmit = async (e) => {
  e.preventDefault();
  const st = document.getElementById('c-status');
  st.style.color = '#64748b';
  st.textContent = '送信しています…';
  try {
    const r = await fetch('/api/contact', {
      method: 'POST',
      body: JSON.stringify({
        name: document.getElementById('c-name').value,
        email: document.getElementById('c-email').value,
        message: document.getElementById('c-msg').value,
      })
    });
    const d = await r.json();
    if (d.ok) {
      st.style.color = '#16a34a';
      st.textContent = 'お問い合わせを受け付けました。ご連絡ありがとうございます。';
      e.target.reset();
    } else {
      st.style.color = '#dc2626';
      st.textContent = d.error || '送信に失敗しました。';
    }
  } catch (_) {
    st.style.color = '#dc2626';
    st.textContent = '通信エラーが発生しました。時間をおいて再度お試しください。';
  }
};
</script>
<h2>運営者情報</h2>
<p><b>運営者</b>：zelria.net 管理チーム（個人運営）<br><b>サイトURL</b>：https://zelria.net/</p>"#,
    )
}

fn guides_index_html() -> String {
    legal_page(
        "Minecraft サーバー運用・接続ガイド記事一覧",
        r##"<p>zelria.net をはじめ、Minecraft のマルチプレイサーバーを快適に運用・接続するための実践ガイドを図解付きでまとめています。初心者の方のサーバー選びから、ラグ対策・バックアップ・トラブル解決まで網羅しています。</p>
<div class="grid">
  <a class="gcard" href="/guides/bedrock-connect">
    <svg viewBox="0 0 400 150" width="100%" style="display:block;background:#34495e"><rect x="40" y="40" width="90" height="70" rx="8" fill="#2ecc71"/><text x="85" y="80" fill="#fff" font-size="14" font-weight="bold" text-anchor="middle">PC / スマホ</text><path d="M140 75 L250 75" stroke="#ecf0f1" stroke-width="4" stroke-dasharray="6 6"/><rect x="260" y="30" width="100" height="90" rx="8" fill="#2c3e50" stroke="#2ecc71" stroke-width="3"/><text x="310" y="80" fill="#fff" font-size="14" font-weight="bold" text-anchor="middle">zelria.net</text></svg>
    <div class="gcard-body"><h3>【完全版】Minecraft 統合版で外部サーバーに接続する方法</h3><p>PC・スマホ・家庭用ゲーム機からの接続手順とエラー対処法を詳しく解説します。</p></div>
  </a>
  <a class="gcard" href="/guides/java-vs-bedrock">
    <svg viewBox="0 0 400 150" width="100%" style="display:block;background:#1e293b"><rect x="35" y="38" width="100" height="74" rx="8" fill="#27ae60"/><text x="85" y="80" fill="#fff" font-size="13" font-weight="bold" text-anchor="middle">統合版 BDS</text><rect x="150" y="38" width="100" height="74" rx="8" fill="#3b82f6"/><text x="200" y="80" fill="#fff" font-size="13" font-weight="bold" text-anchor="middle">Java Paper</text><rect x="265" y="38" width="100" height="74" rx="8" fill="#6366f1"/><text x="315" y="80" fill="#fff" font-size="13" font-weight="bold" text-anchor="middle">Geyser</text></svg>
    <div class="gcard-body"><h3>【徹底比較】Java版（Paper）・統合版（BDS）・クロスプレイの違いと選び方</h3><p>参加メンバーの端末に合わせた最適なエディションとサーバーソフトの選び方を比較します。</p></div>
  </a>
  <a class="gcard" href="/guides/server-optimization">
    <svg viewBox="0 0 400 150" width="100%" style="display:block;background:#2c3e50"><rect x="70" y="28" width="60" height="92" rx="4" fill="#e74c3c"/><text x="100" y="138" fill="#bdc3c7" font-size="11" text-anchor="middle">未最適化</text><rect x="260" y="75" width="60" height="45" rx="4" fill="#2ecc71"/><text x="290" y="138" fill="#2ecc71" font-size="11" font-weight="bold" text-anchor="middle">軽量チューニング</text></svg>
    <div class="gcard-body"><h3>なぜマイクラサーバーは重いのか？描画距離・zram・Paper 軽量化の仕組み</h3><p>チャンク読み込み・エンティティ稼働範囲・メモリ管理の観点からラグを減らすコツを解説します。</p></div>
  </a>
  <a class="gcard" href="/guides/world-backup-guide">
    <svg viewBox="0 0 400 150" width="100%" style="display:block;background:#0f766e"><rect x="55" y="42" width="100" height="66" rx="8" fill="#14b8a6"/><text x="105" y="80" fill="#fff" font-size="13" font-weight="bold" text-anchor="middle">ワールドデータ</text><path d="M165 75 L235 75" stroke="#fff" stroke-width="4"/><rect x="245" y="42" width="110" height="66" rx="8" fill="#2563eb"/><text x="300" y="80" fill="#fff" font-size="13" font-weight="bold" text-anchor="middle">Google Drive</text></svg>
    <div class="gcard-body"><h3>ワールドデータを絶対に失わないためのバックアップ完全ガイド</h3><p>荒らし被害やバージョンアップ時の破損に備える、定期バックアップと復元手順をまとめました。</p></div>
  </a>
  <a class="gcard" href="/guides/multiplayer-troubleshoot">
    <svg viewBox="0 0 400 150" width="100%" style="display:block;background:#475569"><circle cx="200" cy="75" r="42" fill="#f59e0b"/><text x="200" y="86" fill="#fff" font-size="34" font-weight="bold" text-anchor="middle">?</text></svg>
    <div class="gcard-body"><h3>「サーバーに接続できません」が出たときの原因別チェックリスト</h3><p>タイムアウト・バージョン不一致・ポート入力ミスなど、よくあるエラーの解決手順を解説します。</p></div>
  </a>
  <a class="gcard" href="/guides/lag-reduction"><div class="gcard-body"><h3>マイクラのラグを減らす10の方法【端末側・サーバー側】</h3><p>カクつき・ブロックが戻る・モブがワープする原因と、今日からできる具体的な対策を解説します。</p></div></a>
  <a class="gcard" href="/guides/anti-griefing"><div class="gcard-body"><h3>マルチサーバーの荒らし対策・ルール作り完全ガイド</h3><p>ホワイトリスト・権限設定・バックアップ運用・トラブル時の対応手順をまとめました。</p></div></a>
  <a class="gcard" href="/guides/beginner-multiplayer"><div class="gcard-body"><h3>はじめてのマイクラマルチプレイ入門｜友達と遊ぶ4つの方法</h3><p>Realms・LAN・フレンド参加・外部サーバーの違いと、目的別のおすすめを比較します。</p></div></a>
</div>"##,
    )
}

fn article_connect_html() -> String {
    legal_page(
        "【完全版】Minecraft 統合版（Bedrock）で外部サーバーに接続する方法と注意点",
        r##"<p>Minecraft 統合版（Bedrock Edition）の大きな魅力は、Windows PC、iPhone、Android、Nintendo Switch、PlayStation など異なる機種同士で同じワールドに集まって遊べるクロスプレイにあります。本記事では、zelria.net で作成した外部サーバーへ接続するための具体的な手順と、接続できない場合の原因・対処法を詳しく解説します。</p>

<figure>
  <svg viewBox="0 0 640 180" width="100%" style="max-width:600px">
    <rect x="20" y="25" width="160" height="130" rx="8" fill="#2c3e50"/>
    <text x="100" y="75" fill="#fff" font-size="15" font-weight="bold" text-anchor="middle">プレイヤー端末</text>
    <text x="100" y="100" fill="#bdc3c7" font-size="12" text-anchor="middle">PC / iOS / Android</text>
    <path d="M190 90 L440 90" stroke="#27ae60" stroke-width="4" stroke-dasharray="8 5"/>
    <text x="315" y="78" fill="#27ae60" font-size="13" font-weight="bold" text-anchor="middle">zelria.net : 19132</text>
    <rect x="450" y="25" width="170" height="130" rx="8" fill="#27ae60"/>
    <text x="535" y="75" fill="#fff" font-size="15" font-weight="bold" text-anchor="middle">専用サーバー</text>
    <text x="535" y="100" fill="#ecfdf5" font-size="12" text-anchor="middle">24時間いつでも参加可能</text>
  </svg>
  <figcaption>図1：外部サーバー型マルチプレイの接続イメージ</figcaption>
</figure>

<h2>1. 外部サーバーと「フレンドのワールド」の違い</h2>
<p>マイクラ統合版でマルチプレイをする方法には、大きく分けて「誰かのワールドにフレンドとして参加する方法（ホスト型）」と、「専用サーバーに接続する方法（外部サーバー型）」の2種類があります。フレンド参加型ではホスト役のプレイヤーがゲームを終了すると全員が切断されてしまいますが、外部サーバー型であればホストがオフラインでも他のメンバーが好きな時間にログインして建築やサバイバルの続きを楽しめます。</p>

<h2>2. PC（Windows）・スマートフォン（iOS / Android）からの接続手順</h2>
<p>PC やスマートフォン版では、ゲーム内メニューから直接サーバーアドレスを入力して追加できます。手順は以下の通りです。</p>
<ol>
  <li>Minecraft を起動し、タイトル画面から「遊ぶ」を選択します。</li>
  <li>上部のタブから「サーバー」を選び、画面を下にスクロールして「サーバーを追加」ボタンをクリックします。</li>
  <li>「サーバー名」にわかりやすい名前（例：マイサーバー）を入力します。</li>
  <li>「サーバーアドレス」に、管理パネルに表示されているアドレス（例：<code>zelria.net</code>）を正確に入力します。</li>
  <li>「ポート」には <code>19132</code> を入力します（初期値のままになっている場合が多いです）。</li>
  <li>「保存」を押してリストに追加されたサーバーを選択し、「サーバーに参加」をクリックします。</li>
</ol>

<div class="tip"><b>ポイント：</b>アドレスに全角文字や余分なスペースが入ると接続できません。管理パネルの「アドレスをコピー」ボタンを使うのが確実です。</div>

<h2>3. 接続できないときのチェック表</h2>
<table>
  <tr><th>症状</th><th>主な原因</th><th>対処法</th></tr>
  <tr><td>サーバーが見つからない</td><td>アドレスの入力ミス・DNS未反映</td><td>管理パネルからアドレスをコピーし直す</td></tr>
  <tr><td>接続がタイムアウトする</td><td>サーバーが停止中、またはポート不一致</td><td>パネルでステータスが「オンライン」か確認する</td></tr>
  <tr><td>バージョン違いで入れない</td><td>アプリとサーバーのバージョン差</td><td>Minecraft アプリを最新へアップデートする</td></tr>
</table>

<h2>4. 家庭用ゲーム機（Switch / PlayStation / Xbox）での注意点</h2>
<p>Nintendo Switch や PlayStation などの家庭用ゲーム機版では、プラットフォームの仕様上「サーバーを追加」ボタンが標準では表示されない場合があります。同一のローカルネットワーク（同じWi-Fi内）にサーバーがある場合は「フレンド」タブやLANゲームとして自動検出されることがありますが、インターネット経由の外部サーバーへ接続する場合は、DNS設定を利用した接続方法や、PC・スマホ版との併用が必要になるケースがあります。</p>"##,
    )
}

fn article_opt_html() -> String {
    legal_page(
        "なぜマイクラサーバーは重いのか？超軽量サーバーエンジンの仕組みと快適化のコツ",
        r##"<p>マインクラフトのマルチプレイサーバーを自分で立てたり、無料ホスティングサービスを利用したりした際、「ブロックを掘ってもすぐに戻ってしまう」「敵モブの動きがカクつく」「数人入っただけでメモリ不足になる」といった経験をした方は多いのではないでしょうか。本記事では、マインクラフトのサーバーが重くなる技術的な理由と、zelria.net で採用している超軽量設計の仕組み、さらに快適化のコツを解説します。</p>

<figure>
  <svg viewBox="0 0 640 180" width="100%" style="max-width:600px">
    <rect x="40" y="35" width="230" height="45" rx="4" fill="#e74c3c"/>
    <text x="155" y="63" fill="#fff" font-size="13" font-weight="bold" text-anchor="middle">従来サーバー（500MB〜2GB）</text>
    <rect x="40" y="100" width="32" height="45" rx="4" fill="#27ae60"/>
    <text x="85" y="128" fill="#2c3e50" font-size="13" font-weight="bold">軽量エンジン（数MB〜）</text>
  </svg>
  <figcaption>図1：待機時〜稼働時メモリ消費量のイメージ比較</figcaption>
</figure>

<h2>1. 従来のサーバーが大量のメモリとCPUを消費する理由</h2>
<p>一般的な公式サーバーや Java 版のサーバーソフトウェアは、1つのワールドを動かすだけでも数百MBから数GB単位のメモリ（RAM）を消費します。その最大の理由は「チャンクデータの常駐」と「毎秒20回（20TPS）のワールド更新処理」にあります。プレイヤーが移動するたびに周囲 16×16 ブロック（高さ384ブロック）の空間データであるチャンクを大量に生成・読み込みし、それをメモリ上に展開し続けるため、参加人数が増えるほどメモリ消費が雪だるま式に膨らんでいきます。</p>

<h2>2. 超軽量エンジンにおける効率化のアプローチ</h2>
<p>zelria.net のバックエンドで動作している軽量エンジンは、こうした従来型のボトルネックを解消するために設計されています。</p>
<ul>
  <li><b>チャンクキャッシュとオンデマンド生成</b>：地形を数式ベースで高速に生成し、一度生成したチャンクのバイナリデータをメモリ上でキャッシュします。同じ場所を別のプレイヤーが歩いたり、再ログインしたりする際の再計算を省くことで、CPU負荷を極限まで抑えています。</li>
  <li><b>ネイティブバイナリによる低メモリ稼働</b>：仮想マシン（JVM）を介さずネイティブコードとして直接実行されるため、待機中のメモリ消費を数MBレベルに抑えられます。これにより、順番待ちなしでの即時起動が可能になります。</li>
  <li><b>無操作時の省電力・低CPU設計</b>：プレイヤーが接続していない時間帯は無駄なループを回さず、CPU使用率をほぼ 0% に保ちます。</li>
</ul>

<h2>3. 描画距離と通信量の目安</h2>
<table>
  <tr><th>描画距離</th><th>読み込むチャンク数</th><th>おすすめ環境</th></tr>
  <tr><td>4〜6 チャンク</td><td>約 81〜169 チャンク</td><td>スマホ・低速回線・大人数マルチ</td></tr>
  <tr><td>8〜12 チャンク</td><td>約 289〜625 チャンク</td><td>PC・光回線・建築メイン</td></tr>
</table>

<div class="tip"><b>快適化のコツ：</b>少し重く感じたら、マインクラフト側の設定で「表示距離（描画距離）」を 6〜8 チャンク程度に下げると、通信量とカクつきが大きく改善します。</div>"##,
    )
}

fn article_lag_html() -> String {
    legal_page(
        "マイクラのラグを減らす10の方法【端末側・サーバー側の両面から解説】",
        r##"<p class="tip" style="background:#f8fafc;border-left-color:#94a3b8">公開日：2026年12月22日 / 執筆：zelria.net 管理チーム</p>
<p>マルチプレイ中に「掘ったブロックが元に戻る」「モブが瞬間移動する」「チャットが遅れて届く」といった症状が出る場合、その原因は大きく分けて<b>①プレイヤー端末の処理落ち（FPS低下）</b>、<b>②通信経路の遅延（Ping）</b>、<b>③サーバー側の処理落ち（TPS低下）</b>の3種類に分類できます。原因によって有効な対策がまったく異なるため、まずはどのタイプのラグなのかを切り分けることが重要です。本記事では、実際にサーバーを運営している立場から、効果の大きい順に10個の対策を紹介します。</p>
<h2>1. ラグの種類を見分ける</h2>
<table><tr><th>症状</th><th>主な原因</th><th>見分け方</th></tr>
<tr><td>画面全体がカクカクする</td><td>端末の処理落ち（FPS）</td><td>シングルプレイでも重いなら端末側</td></tr>
<tr><td>ブロックが戻る・攻撃が当たらない</td><td>通信遅延（Ping）</td><td>Wi-Fiからモバイル回線に変えると変化する</td></tr>
<tr><td>全員同時にモブや時間が止まる</td><td>サーバー処理落ち（TPS）</td><td>参加者全員が同じタイミングで重くなる</td></tr></table>
<h2>2. 端末側でできる対策（1〜4）</h2>
<ol>
<li><b>描画距離を6〜8チャンクに下げる</b>：読み込むチャンク数は描画距離の2乗に比例して増えるため、12チャンクから8チャンクに下げるだけで処理量は半分以下になります。</li>
<li><b>美しい空・ファンシーグラフィックをオフにする</b>：特にスマートフォンや Switch では効果が大きい設定です。</li>
<li><b>バックグラウンドアプリを終了する</b>：メモリ不足になるとチャンクの再読み込みが頻発します。</li>
<li><b>リソースパックを軽量なものにする</b>：高解像度テクスチャは VRAM を大きく消費します。</li>
</ol>
<h2>3. 通信面の対策（5〜7）</h2>
<ol start="5">
<li><b>5GHz帯Wi-Fiまたは有線LANを使う</b>：2.4GHz帯は電子レンジや近隣の電波と干渉しやすく、パケットロスの原因になります。</li>
<li><b>国内サーバーを選ぶ</b>：海外の無料ホスティングは日本からの往復遅延が150〜250msに達することがあります。zelria.net は日本国内ノードで運用しているため、一般的な光回線であれば数十ms程度で接続できます。</li>
<li><b>大容量ダウンロードを同時に行わない</b>：動画視聴やゲームのアップデートと並行すると上り帯域が圧迫されます。</li>
</ol>
<h2>4. サーバー側の対策（8〜10）</h2>
<ol start="8">
<li><b>エンティティを増やしすぎない</b>：大量の動物牧場やアイテムの放置は、サーバーの処理時間を大きく消費します。不要なドロップアイテムは定期的に回収しましょう。</li>
<li><b>常時稼働する大型装置を控える</b>：高速クロック回路やホッパーを多用した仕分け機は、毎tick処理が発生します。</li>
<li><b>軽量化されたサーバーソフトを選ぶ</b>：Java版であれば Paper のように、エンティティ処理やチャンク読み込みを最適化したサーバーソフトを使うことでTPS低下を防げます。</li>
</ol>
<div class="tip"><b>まとめ：</b>まずは「自分だけ重いのか、全員重いのか」を確認しましょう。自分だけなら端末と回線、全員なら装置やエンティティ数を見直すのが近道です。</div>"##,
    )
}

fn article_grief_html() -> String {
    legal_page(
        "マルチサーバーの荒らし対策・ルール作り完全ガイド",
        r##"<p class="tip" style="background:#f8fafc;border-left-color:#94a3b8">公開日：2026年12月22日 / 執筆：zelria.net 管理チーム</p>
<p>友達同士で始めたサーバーでも、参加者が増えるにつれて「建築物を壊された」「チェストの中身が盗まれた」「TNTで地形を吹き飛ばされた」といったトラブルは起こりがちです。荒らし被害は一度起きると人間関係にも影響するため、<b>事前の予防</b>と<b>起きた後の復旧手段</b>の両方を準備しておくことが大切です。本記事では、小規模サーバーでも無理なく実践できる荒らし対策を、予防・検知・復旧の3段階で解説します。</p>
<h2>1. 予防：参加者を限定する</h2>
<p>最も効果的な対策は、知らない人を入れないことです。統合版の公式サーバー（BDS）では <code>allow-list</code>（許可リスト）を有効にすると、登録したプレイヤー以外は接続できなくなります。SNSで参加者を募集する場合も、まずは Discord などで一定期間交流してから招待する「段階的な受け入れ」がおすすめです。</p>
<h2>2. 予防：権限を分ける</h2>
<table><tr><th>権限レベル</th><th>できること</th><th>付与する相手</th></tr>
<tr><td>オペレーター</td><td>全コマンドの実行</td><td>サーバー管理者のみ</td></tr>
<tr><td>メンバー</td><td>通常のプレイ</td><td>信頼できる友人</td></tr>
<tr><td>ビジター</td><td>閲覧のみ（破壊・設置不可）</td><td>初めて参加する人</td></tr></table>
<p>オペレーター権限は「便利だから」と全員に渡しがちですが、ゲームモード変更やテレポートが自由にできてしまうため、管理者以外には付与しないのが鉄則です。</p>
<h2>3. 予防：ルールを明文化する</h2>
<p>「他人の建築物を勝手に改造しない」「共有チェストのアイテムは必要な分だけ使う」「TNTは指定エリアのみ」など、当たり前に思えることでも文章にして共有しておくと、トラブル時の判断基準になります。看板や本と羽根ペンを使ってスポーン地点にルールを掲示しておくのも効果的です。</p>
<h2>4. 復旧：定期バックアップを習慣にする</h2>
<p>どれだけ予防しても、事故や誤操作をゼロにすることはできません。大型建築の完成後や新メンバーの招待前など、節目ごとにワールドのバックアップを取っておけば、被害が出ても数分で元に戻せます。zelria.net の管理パネルでは、ワールドを専用形式（.zelword）で保存し、ご自身の Google Drive に保管することもできます。</p>
<div class="tip"><b>荒らしに遭ったときの手順：</b>①該当プレイヤーを切断・許可リストから削除 → ②サーバーを停止 → ③被害前のバックアップから復元 → ④再発防止のため権限設定を見直す、の順で対応しましょう。</div>"##,
    )
}

fn article_beginner_html() -> String {
    legal_page(
        "はじめてのマイクラマルチプレイ入門｜友達と一緒に遊ぶ4つの方法を比較",
        r##"<p class="tip" style="background:#f8fafc;border-left-color:#94a3b8">公開日：2026年12月22日 / 執筆：zelria.net 管理チーム</p>
<p>Minecraft（マインクラフト）の楽しさが何倍にもなるのが、友達と同じワールドで遊ぶマルチプレイです。しかし、いざ始めようとすると「Realms」「LAN」「サーバー」など選択肢が多く、どれを選べばよいか迷ってしまう方も多いのではないでしょうか。本記事では、マルチプレイを始める4つの代表的な方法について、費用・手軽さ・できることの違いをわかりやすく比較します。</p>
<h2>1. 4つの方法の比較表</h2>
<table><tr><th>方法</th><th>費用</th><th>ホスト不在時</th><th>向いている人</th></tr>
<tr><td>LAN（同じWi-Fi）</td><td>無料</td><td>遊べない</td><td>家族・同じ家にいる友達</td></tr>
<tr><td>フレンドのワールドに参加</td><td>無料</td><td>遊べない</td><td>少人数で短時間遊ぶ</td></tr>
<tr><td>Realms（公式有料サービス）</td><td>月額制</td><td>遊べる</td><td>設定不要で手軽に遊びたい</td></tr>
<tr><td>外部サーバー（ホスティング）</td><td>無料〜有料</td><td>遊べる</td><td>大人数・自由な設定で遊びたい</td></tr></table>
<h2>2. LAN・フレンド参加の特徴</h2>
<p>最も手軽なのが、同じネットワーク内で遊ぶLANや、Xbox フレンドのワールドに参加する方法です。追加費用はかかりませんが、ワールドを開いているホストがゲームを終了すると全員が切断されるため、「好きな時間に各自が遊ぶ」スタイルには向きません。</p>
<h2>3. Realms の特徴</h2>
<p>Realms は Mojang が提供する公式の有料サーバーサービスです。複雑な設定なしで24時間いつでも友達が参加できる反面、参加人数に上限があり、サーバーソフトやプラグインを自由に選ぶことはできません。</p>
<h2>4. 外部サーバーの特徴</h2>
<p>外部のホスティングサービスを使うと、ホストがオフラインでもワールドが残り、参加人数や設定を自由に決められます。統合版向けの公式サーバー（BDS）、プラグインが使える Java版の Paper、統合版と Java版が一緒に遊べるクロスプレイ（Geyser）など、遊び方に合わせて選べるのが最大の魅力です。</p>
<p>zelria.net では、プレイヤーがいないときは自動的にスリープし、参加リクエストがあると自動で起動する仕組みを採用しているため、無駄なく無料で運用できます。</p>
<h2>5. 目的別のおすすめ</h2>
<ul>
<li><b>家族や兄弟と同じ部屋で遊ぶ</b> → LAN</li>
<li><b>たまに数人で短時間遊ぶ</b> → フレンドのワールドに参加</li>
<li><b>お金を払ってでも設定の手間をなくしたい</b> → Realms</li>
<li><b>無料で、いつでも誰でも入れるワールドが欲しい</b> → 外部サーバー</li>
</ul>
<div class="tip"><b>次のステップ：</b>外部サーバーへの具体的な接続方法は <a href="/guides/bedrock-connect">統合版で外部サーバーに接続する方法</a> で詳しく解説しています。</div>"##,
    )
}

fn article_editions_html() -> String {
    legal_page(
        "【徹底比較】Java版（Paper）・統合版（BDS）・クロスプレイ（Geyser）の違いと選び方",
        r##"<p>Minecraft のマルチプレイサーバーを新しく立ち上げるとき、最初に迷うのが「どのエディション・サーバーソフトを選ぶべきか？」という点です。特に友達同士で遊んでいる端末が Windows PC・Mac・スマートフォン・Nintendo Switch・PlayStation などバラバラな場合、選び方を間違えると「せっかくサーバーを立てたのに一緒に参加できない」という事態になりがちです。本記事では、zelria.net で選べる3種類のサーバー構成の特徴と最適な選び方を徹底比較します。</p>

<figure>
  <svg viewBox="0 0 640 175" width="100%" style="max-width:600px">
    <rect x="20" y="20" width="180" height="135" rx="8" fill="#1e8449"/>
    <text x="110" y="54" fill="#fff" font-size="14" font-weight="bold" text-anchor="middle">統合版 (公式 BDS)</text>
    <text x="110" y="84" fill="#d5f5e3" font-size="12" text-anchor="middle">スマホ / Switch / PS</text>
    <text x="110" y="106" fill="#d5f5e3" font-size="12" text-anchor="middle">Windows 統合版</text>
    <text x="110" y="134" fill="#fff" font-size="11" font-weight="bold" text-anchor="middle">超軽量・純正バニラ</text>
    <rect x="230" y="20" width="180" height="135" rx="8" fill="#1d4ed8"/>
    <text x="320" y="54" fill="#fff" font-size="14" font-weight="bold" text-anchor="middle">Java版 (Paper)</text>
    <text x="320" y="84" fill="#dbeafe" font-size="12" text-anchor="middle">Windows / Mac / Linux</text>
    <text x="320" y="106" fill="#dbeafe" font-size="12" text-anchor="middle">豊富なプラグイン対応</text>
    <text x="320" y="134" fill="#fff" font-size="11" font-weight="bold" text-anchor="middle">高機能・カスタム向け</text>
    <rect x="440" y="20" width="180" height="135" rx="8" fill="#4338ca"/>
    <text x="530" y="54" fill="#fff" font-size="14" font-weight="bold" text-anchor="middle">クロスプレイ (Geyser)</text>
    <text x="530" y="84" fill="#e0e7ff" font-size="12" text-anchor="middle">Java版 + 統合版</text>
    <text x="530" y="106" fill="#e0e7ff" font-size="12" text-anchor="middle">全機種で同じ世界へ</text>
    <text x="530" y="134" fill="#fff" font-size="11" font-weight="bold" text-anchor="middle">混在グループに最適</text>
  </svg>
  <figcaption>図1：3つのサーバー構成の対応端末と特徴</figcaption>
</figure>

<h2>1. 3つのサーバー構成の比較表</h2>
<table>
  <tr><th>項目</th><th>統合版（公式 BDS）</th><th>Java版（Paper）</th><th>クロスプレイ（Paper + Geyser）</th></tr>
  <tr><td>対応端末</td><td>スマホ・Switch・PS・Xbox・Win統合版</td><td>PC（Windows / Mac / Linux）</td><td>Java版と統合版の両方</td></tr>
  <tr><td>動作の軽さ</td><td>非常に軽い（C++ネイティブ）</td><td>軽い（公式バニラより大幅に高速）</td><td>普通（プロトコル変換分やや負荷増）</td></tr>
  <tr><td>プラグイン拡張</td><td>アドオン（ビヘイビアパック）</td><td>Spigot / Paper プラグイン対応</td><td>Paper プラグイン対応</td></tr>
  <tr><td>おすすめの遊び方</td><td>統合版だけの友達同士サバイバル</td><td>PC勢での経済・ミニゲーム・建築</td><td>PC勢とスマホ・Switch勢の混在マルチ</td></tr>
</table>

<h2>2. 統合版（公式 BDS）を選ぶべきケース</h2>
<p>参加するメンバー全員がスマートフォン（iPhone / Android）、Nintendo Switch、PlayStation、または Windows の統合版（Bedrock Edition）で遊んでいる場合は、迷わず <b>統合版（公式 BDS）</b> を選ぶのがベストです。C++ で書かれた公式サーバーソフトウェアのためメモリ消費が非常に少なく、起動も数秒で完了します。レッドストーン回路やモブの挙動も完全な統合版仕様のまま動作するため、YouTube 等で紹介されている統合版向けのトラップ装置がそのまま動きます。</p>

<h2>3. Java版（Paper）を選ぶべきケース</h2>
<p>参加メンバー全員が PC（Windows / Mac / Linux）の Java Edition を使っている場合は <b>Java版（Paper）</b> が最適です。Paper は Mojang 公式の Java サーバーをベースに、チャンク読み込みの非同期化やエンティティ処理の最適化を施した定番の軽量化サーバーです。さらに土地保護プラグインや経済システム、テレポートコマンドなど世界中の膨大なプラグインを導入できるため、大規模な建築サーバーや生活サーバーに強いのが特徴です。</p>

<h2>4. クロスプレイ（Paper + Geyser）を選ぶべきケースと注意点</h2>
<p>「自分は PC の Java版だけど、友達はスマホや Switch の統合版」という混在グループでは、<b>クロスプレイ（Paper + Geyser + Floodgate）</b> を選びます。内部的には Java版の Paper サーバーが動きつつ、GeyserMC が統合版クライアントの通信をリアルタイムで翻訳することで、同じワールドに一緒にログインできます。また Floodgate を併用しているため、統合版プレイヤーが Java版アカウントを追加購入する必要もありません。</p>

<div class="tip"><b>クロスプレイの注意点：</b>ワールドの仕様は Java版ベースになるため、統合版プレイヤーから見るとオフハンド（左手）の挙動や戦闘のクールタイムが少し Java版寄りになります。全員が統合版なら公式 BDS のほうがより快適に遊べます。</div>

<h2>5. まとめ：迷ったときの選び方チャート</h2>
<ul>
  <li>全員がスマホ・Switch・PS・Windows 統合版 → <b>統合版（公式 BDS）</b></li>
  <li>全員が PC（Java Edition） → <b>Java版（Paper）</b></li>
  <li>Java版と統合版の両方が混ざっている → <b>クロスプレイ（Paper + Geyser）</b></li>
</ul>
<p>zelria.net では1アカウントにつき最大5つまで部屋を作成できるため、サバイバル用は統合版 BDS、プラグイン検証用は Java版 Paper といった使い分けも自由に行えます。</p>"##,
    )
}

fn article_backup_html() -> String {
    legal_page(
        "ワールドデータを絶対に失わないためのバックアップ完全ガイド（荒らし対策・Google Drive保存）",
        r##"<p>何十時間もかけて友達と作り上げた拠点やトラップタワー、苦労して集めたネザライト装備が一瞬で消えてしまう――。マルチプレイサーバーを運営していると、クリーパーの大爆発やマグマの誤設置、さらには悪質な荒らし行為やアップデート時のデータ破損など、ワールドデータが失われるリスクは常に存在します。本記事では、初心者でも無理なく続けられる確実なバックアップ運用のコツと、zelria.net の Google Drive 連携（<code>.zelword</code>）を使った安全な保管方法を詳しく解説します。</p>

<figure>
  <svg viewBox="0 0 640 165" width="100%" style="max-width:600px">
    <rect x="25" y="35" width="160" height="95" rx="8" fill="#2c3e50"/>
    <text x="105" y="75" fill="#fff" font-size="14" font-weight="bold" text-anchor="middle">稼働中のワールド</text>
    <text x="105" y="100" fill="#bdc3c7" font-size="12" text-anchor="middle">建築・持ち物データ</text>
    <path d="M195 82 L255 82" stroke="#27ae60" stroke-width="4"/>
    <rect x="265" y="35" width="130" height="95" rx="8" fill="#27ae60"/>
    <text x="330" y="75" fill="#fff" font-size="14" font-weight="bold" text-anchor="middle">.zelword 生成</text>
    <text x="330" y="100" fill="#ecfdf5" font-size="12" text-anchor="middle">ワンクリック圧縮</text>
    <path d="M405 82 L465 82" stroke="#2563eb" stroke-width="4"/>
    <rect x="475" y="35" width="140" height="95" rx="8" fill="#2563eb"/>
    <text x="545" y="75" fill="#fff" font-size="14" font-weight="bold" text-anchor="middle">Google Drive</text>
    <text x="545" y="100" fill="#dbeafe" font-size="12" text-anchor="middle">自分のクラウドに保管</text>
  </svg>
  <figcaption>図1：ワンクリックで自分の Google Drive へ安全にワールドを二重保管する流れ</figcaption>
</figure>

<h2>1. バックアップを取るべき4つのタイミング</h2>
<p>毎日欠かさず手動でバックアップを取るのは大変ですが、以下の「事故が起きやすい4つの節目」だけ押さえておけば、致命的なデータ消失のほとんどを防げます。</p>
<ol>
  <li><b>大型建築やトラップが完成した直後</b>：労力が大きい作業が終わった瞬間に1回保存しておくと安心です。</li>
  <li><b>新しいメンバーを招待する前</b>：SNS や掲示板で募集した初対面のプレイヤーを招く前は、万が一の荒らし対策として必須です。</li>
  <li><b>Minecraft 本体の大型バージョンアップ前</b>：地形生成やブロックIDの仕様が変わるアップデート直前は、互換性トラブルに備えて保存しておきましょう。</li>
  <li><b>長期間（数週間）サーバーを休止する前</b>：無料ホスティングでは一定期間の未利用でデータが整理される場合があるため、自分のクラウドに退避しておくと再開がスムーズです。</li>
</ol>

<h2>2. Google Drive 連携の仕組みとプライバシーの安全性</h2>
<p>zelria.net のバックアップ画面では、作成した <code>.zelword</code> バックアップをご自身の Google Drive へ直接アップロードできます。Google 連携を有効にする際も、通常のログイン時にはメールアドレスとプロフィール情報のみを取得し、<b>Google Drive への保存権限（<code>drive.file</code>）はバックアップ連携ボタンを押したときだけ追加で許可を求める</b>設計になっています。</p>
<p><code>drive.file</code> 権限は「zelria.net が作成したファイルのみ」を扱う限定スコープのため、あなたの Google Drive 内にある写真や他のドキュメントを読み取ることは技術的に一切できません。</p>

<h2>3. サーバー内バックアップとクラウド保管の違い</h2>
<table>
  <tr><th>保管場所</th><th>メリット</th><th>注意点</th></tr>
  <tr><td>サーバー内スロット</td><td>管理パネルから1クリックで即座に復元できる</td><td>枠数上限（標準1枠・最大3枠）がある</td></tr>
  <tr><td>Google Drive 保存</td><td>自分のアカウントに半永久的に残せる・端末からも確認可能</td><td>初回のみ「Drive 連携を有効にする」の許可が必要</td></tr>
</table>

<div class="tip"><b>復元時のポイント：</b>バックアップから復元を実行したあとは、必ず管理パネルからサーバーを「再起動」してください。稼働中のメモリに古いチャンクが残っている状態を防ぎ、確実にバックアップ時点の世界へ戻せます。</div>"##,
    )
}

fn article_troubleshoot_html() -> String {
    legal_page(
        "マイクラマルチで「サーバーに接続できません」が出たときの原因別チェックリスト",
        r##"<p>せっかくサーバーを作成して友達にアドレスを教えたのに、「サーバーに接続できませんでした」「サーバーが見つかりません」「古いサーバーです」といったエラーが表示されて入れないことは、Minecraft マルチプレイで最も多いトラブルです。しかし、原因の9割以上は決まった5つのポイントに集約されます。本記事では、エラーメッセージ別に確認すべき項目をチェックリスト形式で解説します。</p>

<figure>
  <svg viewBox="0 0 640 165" width="100%" style="max-width:600px">
    <rect x="20" y="30" width="125" height="105" rx="6" fill="#334155"/>
    <text x="82" y="75" fill="#fff" font-size="12" font-weight="bold" text-anchor="middle">1. サーバー状態</text>
    <text x="82" y="98" fill="#cbd5e1" font-size="11" text-anchor="middle">起動/残高確認</text>
    <rect x="175" y="30" width="125" height="105" rx="6" fill="#334155"/>
    <text x="237" y="75" fill="#fff" font-size="12" font-weight="bold" text-anchor="middle">2. アドレス/ポート</text>
    <text x="237" y="98" fill="#cbd5e1" font-size="11" text-anchor="middle">半角・番号一致</text>
    <rect x="330" y="30" width="125" height="105" rx="6" fill="#334155"/>
    <text x="392" y="75" fill="#fff" font-size="12" font-weight="bold" text-anchor="middle">3. バージョン</text>
    <text x="392" y="98" fill="#cbd5e1" font-size="11" text-anchor="middle">アプリと一致</text>
    <rect x="485" y="30" width="135" height="105" rx="6" fill="#27ae60"/>
    <text x="552" y="75" fill="#fff" font-size="12" font-weight="bold" text-anchor="middle">4. 回線・アカウント</text>
    <text x="552" y="98" fill="#ecfdf5" font-size="11" text-anchor="middle">サインイン状態</text>
  </svg>
  <figcaption>図1：接続エラー時に上から順に確認する4ステップ</figcaption>
</figure>

<h2>1. 症状別の原因と解決早見表</h2>
<table>
  <tr><th>表示されるエラー</th><th>もっとも多い原因</th><th>今すぐできる対処法</th></tr>
  <tr><td>サーバー起動中です。もう一度試してください。</td><td>スリープ待機中からの自動起動直後</td><td>5〜15秒待ってからもう一度「参加」を押す</td></tr>
  <tr><td>この部屋のジェム残高が 0 です</td><td>部屋ジェムタンクが空になっている</td><td>管理パネルから部屋にジェムを投入する</td></tr>
  <tr><td>サーバーが見つかりません / 接続できません</td><td>アドレスまたはポート番号の入力ミス</td><td>管理パネルのコピーボタンで半角のまま貼り直す</td></tr>
  <tr><td>古いクライアント / 古いサーバーです</td><td>アプリとサーバーのバージョン不一致</td><td>アプリストアで Minecraft を最新に更新する</td></tr>
  <tr><td>Microsoft アカウントでサインインしてください</td><td>Xbox / Microsoft 認証が切れている</td><td>タイトル画面からサインアウト→再サインイン</td></tr>
</table>

<h2>2. 見落としがちな「ポート番号」の入力ミス</h2>
<p>統合版（Bedrock Edition）では初期値としてポート欄に <code>19132</code> が入っています。zelria.net のように部屋ごとに専用のランダムポート（例：<code>27710</code>）が割り当てられるサーバーでは、アドレス欄に <code>n1.addns.net</code> を入れたあと、<b>ポート欄を必ず <code>19132</code> から自分の部屋のポート番号へ書き換える</b>必要があります。</p>
<p>また、Java版（Paper）の場合はポート欄が存在しないため、サーバーアドレス欄に <code>n1.addns.net:27710</code> のように半角コロン（<code>:</code>）で繋げて入力します。全角の「：」や末尾の半角スペースが1文字でも混ざると接続できなくなるためご注意ください。</p>

<h2>3. スリープ待機からの自動起動（Scale-to-Zero）の挙動</h2>
<p>zelria.net では、誰も遊んでいない部屋を省電力スリープ状態にしており、最初の1人が接続したタイミングで自動起動する仕組みを採用しています。そのため、スリープ中の部屋に最初にアクセスした瞬間だけ「サーバー起動中です。もう一度試してください。」という案内が表示されることがあります。これは故障ではなく正常な起動処理ですので、公式 BDS なら約5秒、Java版 Paper なら約15秒待ってから再度接続してください。</p>

<h2>4. エラー詳細ページ（error.zelria.net）の活用</h2>
<p>切断画面に <code>https://error.zelria.net/...</code> の URL が表示されている場合、ブラウザでそのページを開くと、対象サーバーが現在「起動中」なのか「起動完了（今すぐ参加可能）」なのかをリアルタイムで確認できます。何度試しても解決しない場合は、<a href="/contact">お問い合わせフォーム</a> からエラーIDと部屋番号をお知らせください。</p>"##,
    )
}

fn resolve_room_file_path(query: &str, rel: &str) -> Result<std::path::PathBuf, String> {
    let Some(slug) = query_param(query, "slug") else {
        return Err("部屋が見つかりません".to_string());
    };
    if slug.is_empty() || slug.contains("..") || slug.contains('/') {
        return Err("部屋スラッグが不正です".to_string());
    }
    let clean = rel.trim().trim_start_matches('/').replace('\\', "/");
    if clean.contains("..") || clean.starts_with('/') {
        return Err("不正なパスです".to_string());
    }
    let base = std::path::PathBuf::from(format!("tenants/{}", slug));
    Ok(if clean.is_empty() { base } else { base.join(clean) })
}

fn files_list_json(query: &str) -> String {
    let path_param = query_param(query, "path").unwrap_or_default();
    let dir = match resolve_room_file_path(query, &path_param) {
        Ok(p) => p,
        Err(e) => return serde_json::json!({ "ok": false, "error": e }).to_string(),
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return serde_json::json!({ "ok": true, "path": path_param, "entries": [] }).to_string();
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        items.push(serde_json::json!({
            "name": name,
            "is_dir": is_dir,
            "size": size
        }));
    }
    items.sort_by(|a, b| {
        let ad = a["is_dir"].as_bool().unwrap_or(false);
        let bd = b["is_dir"].as_bool().unwrap_or(false);
        bd.cmp(&ad).then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
    });
    serde_json::json!({ "ok": true, "path": path_param, "entries": items }).to_string()
}

fn files_read_json(query: &str) -> String {
    let path_param = query_param(query, "path").unwrap_or_default();
    let file = match resolve_room_file_path(query, &path_param) {
        Ok(p) => p,
        Err(e) => return serde_json::json!({ "ok": false, "error": e }).to_string(),
    };
    match fs::read_to_string(&file) {
        Ok(content) => serde_json::json!({ "ok": true, "path": path_param, "content": content }).to_string(),
        Err(_) => serde_json::json!({ "ok": false, "error": "ファイルを読み込めません（バイナリまたは存在しません）" }).to_string(),
    }
}

fn files_write_json(query: &str, body: &str) -> String {
    let Ok(req) = serde_json::from_str::<serde_json::Value>(body) else {
        return r#"{"ok":false,"error":"invalid json"}"#.to_string();
    };
    let path_param = req.get("path").and_then(|v| v.as_str()).unwrap_or("");
    let content = req.get("content").and_then(|v| v.as_str()).unwrap_or("");
    let file = match resolve_room_file_path(query, path_param) {
        Ok(p) => p,
        Err(e) => return serde_json::json!({ "ok": false, "error": e }).to_string(),
    };
    match fs::write(&file, content) {
        Ok(_) => r#"{"ok":true}"#.to_string(),
        Err(e) => serde_json::json!({ "ok": false, "error": format!("保存失敗: {}", e) }).to_string(),
    }
}

fn files_delete_json(query: &str, body: &str) -> String {
    let Ok(req) = serde_json::from_str::<serde_json::Value>(body) else {
        return r#"{"ok":false,"error":"invalid json"}"#.to_string();
    };
    let path_param = req.get("path").and_then(|v| v.as_str()).unwrap_or("");
    if path_param.trim().is_empty() {
        return r#"{"ok":false,"error":"パスを指定してください"}"#.to_string();
    }
    let target = match resolve_room_file_path(query, path_param) {
        Ok(p) => p,
        Err(e) => return serde_json::json!({ "ok": false, "error": e }).to_string(),
    };
    let res = if target.is_dir() { fs::remove_dir_all(&target) } else { fs::remove_file(&target) };
    match res {
        Ok(_) => r#"{"ok":true}"#.to_string(),
        Err(e) => serde_json::json!({ "ok": false, "error": format!("削除失敗: {}", e) }).to_string(),
    }
}
