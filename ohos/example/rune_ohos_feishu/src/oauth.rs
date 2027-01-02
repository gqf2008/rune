//! Feishu OAuth for user identities: refreshing a user access token, and the OAuth 2.0 Device
//! Authorization Grant (RFC 8628) behind the authorization login, which needs no redirect URL.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use serde_json::{Value, json};

use crate::api::{call, nonempty, str_of, truncate, url_escape, Cmd, Evt};
use crate::model::UserProfile;

/// POST an `application/x-www-form-urlencoded` request (Feishu OAuth v3 token endpoint).
pub(crate) fn post_form(url: &str, fields: &[(&str, &str)]) -> Result<Value, String> {
    let body: String = fields
        .iter()
        .map(|(k, v)| format!("{}={}", url_escape(k), url_escape(v)))
        .collect::<Vec<_>>()
        .join("&");
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).build();
    let sent = agent
        .post(url)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&body);
    let text = match sent {
        Ok(resp) => resp.into_string().map_err(|e| format!("读取响应失败：{e}"))?,
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            return Err(format_oauth_error(status, &body));
        }
        Err(e) => return Err(format!("网络错误：{e}")),
    };
    let value: Value = serde_json::from_str(&text).map_err(|_| format!("响应不是 JSON：{}", truncate(&text, 160)))?;
    if let Some(code) = value.get("code").and_then(Value::as_i64) {
        if code != 0 {
            return Err(format_oauth_value(&value, code));
        }
    }
    if value.get("access_token").is_none() {
        return Err(format!("OAuth 响应缺少 access_token：{}", truncate(&text, 160)));
    }
    Ok(value)
}

fn format_oauth_error(status: u16, body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        let code = v.get("code").and_then(Value::as_i64).unwrap_or(0);
        return format_oauth_value(&v, if code != 0 { code } else { status as i64 });
    }
    format!("HTTP {status}：{}", truncate(body, 120))
}

fn format_oauth_value(v: &Value, code: i64) -> String {
    let desc = v
        .get("error_description")
        .and_then(Value::as_str)
        .or_else(|| v.get("msg").and_then(Value::as_str))
        .or_else(|| v.get("error").and_then(Value::as_str))
        .unwrap_or("授权请求失败");
    format!("{desc}（code {code}）")
}

/// Loads the personal profile for a user access token.
pub(crate) fn fetch_user_profile(agent: &ureq::Agent, token: &str) -> Result<UserProfile, String> {
    let info = call(agent, "GET", "/authen/v1/user_info", token, None)?;
    let d = info.get("data").cloned().unwrap_or(Value::Null);
    Ok(UserProfile {
        name: nonempty(str_of(&d["name"])).unwrap_or_else(|| "飞书用户".to_string()),
        en_name: nonempty(str_of(&d["en_name"])),
        open_id: str_of(&d["open_id"]),
        user_id: nonempty(str_of(&d["user_id"])),
        tenant_key: nonempty(str_of(&d["tenant_key"])),
        email: nonempty(str_of(&d["email"])).or_else(|| nonempty(str_of(&d["enterprise_email"]))),
        mobile: nonempty(str_of(&d["mobile"])),
        avatar_url: nonempty(str_of(&d["avatar_url"])),
        is_bot: false,
    })
}

/// Refreshes a user access token with its (single-use) refresh token and loads the profile.
pub(crate) fn oauth_login(
    agent: &ureq::Agent,
    app_id: &str,
    app_secret: &str,
    refresh_token: &str,
) -> Result<(String, Option<String>, UserProfile), String> {
    let app_id = app_id.trim();
    let app_secret = app_secret.trim();
    if app_id.is_empty() || app_secret.is_empty() {
        return Err("飞书授权登录需要填写 App ID 和 App Secret".to_string());
    }
    let refresh_token = refresh_token.trim();
    if refresh_token.is_empty() {
        return Err("该账号缺少刷新令牌，请重新授权登录".to_string());
    }
    let v = post_form(
        "https://accounts.feishu.cn/oauth/v3/token",
        &[
            ("grant_type", "refresh_token"),
            ("client_id", app_id),
            ("client_secret", app_secret),
            ("refresh_token", refresh_token),
        ],
    )?;
    let token = str_of(&v["access_token"]);
    let refresh = nonempty(str_of(&v["refresh_token"]));
    let profile = fetch_user_profile(agent, &token)?;
    Ok((token, refresh, profile))
}

/// Scopes requested by the device-flow login. `offline_access` is required for a refresh token.
///
/// Sending as the logged-in user needs both `im:message` and `im:message.send_as_user` (the
/// latter is not implied by the former), and both must also be enabled on the app itself.
pub const DEVICE_SCOPE: &str = concat!(
    "im:message im:message.send_as_user im:message:readonly im:chat:read im:chat.members:read ",
    "im:message.p2p_msg:get_as_user im:message.group_msg:get_as_user offline_access"
);

const DEVICE_AUTH_URL: &str = "https://accounts.feishu.cn/oauth/v1/device_authorization";
const TOKEN_V2_URL: &str = "https://open.feishu.cn/open-apis/authen/v2/oauth/token";

/// Minimal standard Base64 encoder for the HTTP Basic `client_id:client_secret` header.
pub(crate) fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// Response fields of a successful device authorization request.
#[derive(Clone, Debug, Default)]
pub(crate) struct DeviceAuth {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub expires_in: u64,
    pub interval: u64,
}

pub(crate) fn parse_device_auth(v: &Value) -> Result<DeviceAuth, String> {
    let auth = DeviceAuth {
        device_code: str_of(&v["device_code"]),
        user_code: str_of(&v["user_code"]),
        verification_uri: str_of(&v["verification_uri"]),
        verification_uri_complete: nonempty(str_of(&v["verification_uri_complete"]))
            .unwrap_or_else(|| str_of(&v["verification_uri"])),
        expires_in: v["expires_in"].as_u64().unwrap_or(600),
        interval: v["interval"].as_u64().unwrap_or(5).max(1),
    };
    if auth.device_code.is_empty() || auth.user_code.is_empty() || auth.verification_uri_complete.is_empty() {
        return Err(format!(
            "设备授权响应缺少字段：{}",
            truncate(&v.to_string(), 160)
        ));
    }
    Ok(auth)
}

/// Calling `POST /oauth/v1/device_authorization` (Basic auth, form body).
fn device_authorize(
    agent: &ureq::Agent,
    app_id: &str,
    app_secret: &str,
    scope: &str,
) -> Result<DeviceAuth, String> {
    let app_id = app_id.trim();
    let app_secret = app_secret.trim();
    if app_id.is_empty() || app_secret.is_empty() {
        return Err("飞书授权登录需要填写 App ID 和 App Secret".to_string());
    }
    let mut scopes: Vec<&str> = scope.split_whitespace().collect();
    if !scopes.iter().any(|s| *s == "offline_access") {
        scopes.push("offline_access");
    }
    let body = format!(
        "client_id={}&scope={}",
        url_escape(app_id),
        url_escape(&scopes.join(" "))
    );
    let basic = base64_encode(format!("{app_id}:{app_secret}").as_bytes());
    let sent = agent
        .post(DEVICE_AUTH_URL)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .set("Authorization", &format!("Basic {basic}"))
        .send_string(&body);
    let text = match sent {
        Ok(resp) => resp.into_string().map_err(|e| format!("读取响应失败：{e}"))?,
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            return Err(format_oauth_error(status, &body));
        }
        Err(e) => return Err(format!("网络错误：{e}")),
    };
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| format!("响应不是 JSON：{}", truncate(&text, 160)))?;
    parse_device_auth(&value)
}

pub(crate) enum DevicePoll {
    Pending,
    SlowDown,
    Token { access_token: String, refresh_token: Option<String> },
}

/// One poll of the device token endpoint; `authorization_pending` / `slow_down` are normal
/// states while the user has not yet approved the request.
pub(crate) fn parse_device_poll(status: u16, text: &str) -> Result<DevicePoll, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|_| format!("授权响应不是 JSON：{}", truncate(text, 160)))?;
    let token = nonempty(str_of(&value["access_token"]));
    let err = str_of(&value["error"]);
    if let Some(access_token) = token {
        return Ok(DevicePoll::Token {
            access_token,
            refresh_token: nonempty(str_of(&value["refresh_token"])),
        });
    }
    match err.as_str() {
        "authorization_pending" => Ok(DevicePoll::Pending),
        "slow_down" => Ok(DevicePoll::SlowDown),
        _ => {
            let code = value.get("code").and_then(Value::as_i64).unwrap_or(status as i64);
            Err(format_oauth_value(&value, code))
        }
    }
}

fn device_poll(
    agent: &ureq::Agent,
    app_id: &str,
    app_secret: &str,
    device_code: &str,
) -> Result<DevicePoll, String> {
    let payload = json!({
        "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
        "device_code": device_code,
        "client_id": app_id,
        "client_secret": app_secret,
    });
    let sent = agent
        .post(TOKEN_V2_URL)
        .set("Content-Type", "application/json; charset=utf-8")
        .send_string(&payload.to_string());
    let (status, text) = match sent {
        Ok(resp) => (resp.status(), resp.into_string().map_err(|e| format!("读取响应失败：{e}"))?),
        Err(ureq::Error::Status(status, resp)) => (status, resp.into_string().unwrap_or_default()),
        Err(e) => return Err(format!("网络错误：{e}")),
    };
    parse_device_poll(status, &text)
}

/// Runs the RFC 8628 device flow: request a code, emit `Evt::DeviceCode`, poll until the user
/// approves (or the code expires / the flow is cancelled), then hand the token to the worker.
pub(crate) fn device_flow(
    agent: ureq::Agent,
    app_id: String,
    app_secret: String,
    scope: String,
    evt: Sender<Evt>,
    cmd: Sender<Cmd>,
    stop: Arc<AtomicBool>,
) {
    let auth = match device_authorize(&agent, &app_id, &app_secret, &scope) {
        Ok(a) => a,
        Err(e) => {
            let _ = evt.send(Evt::Failed { context: "connect".into(), error: e });
            return;
        }
    };
    let _ = evt.send(Evt::DeviceCode {
        user_code: auth.user_code.clone(),
        verification_uri: auth.verification_uri.clone(),
        verification_uri_complete: auth.verification_uri_complete.clone(),
        expires_in: auth.expires_in,
        interval: auth.interval,
    });
    let mut interval = auth.interval.max(1);
    let mut transient_failures = 0u32;
    let deadline = std::time::Instant::now() + Duration::from_secs(auth.expires_in.max(1));
    loop {
        // Sleep in short slices so a cancel (Logout / new login / leaving the page) is prompt.
        let mut waited = 0u64;
        let total = interval * 1000;
        while waited < total {
            if stop.load(Ordering::Acquire) {
                return;
            }
            let step = (total - waited).min(100);
            std::thread::sleep(Duration::from_millis(step));
            waited += step;
        }
        if stop.load(Ordering::Acquire) {
            return;
        }
        if std::time::Instant::now() >= deadline {
            let _ = evt.send(Evt::Failed {
                context: "connect".into(),
                error: "设备授权已过期，请重新发起授权登录".to_string(),
            });
            return;
        }
        match device_poll(&agent, &app_id, &app_secret, &auth.device_code) {
            Ok(DevicePoll::Pending) => transient_failures = 0,
            Ok(DevicePoll::SlowDown) => {
                transient_failures = 0;
                interval = (interval + 5).min(60);
            }
            Ok(DevicePoll::Token { access_token, refresh_token }) => {
                match fetch_user_profile(&agent, &access_token) {
                    Ok(user) => {
                        let _ = cmd.send(Cmd::DeviceToken {
                            app_id,
                            app_secret,
                            access_token,
                            refresh_token,
                            user,
                        });
                    }
                    Err(e) => {
                        let _ = evt.send(Evt::Failed { context: "connect".into(), error: e });
                    }
                }
                return;
            }
            Err(e) => {
                // Network hiccups while the user is in the browser must not abandon the flow;
                // only a terminal OAuth error (expired / denied / invalid request) ends polling.
                let transient = e.starts_with("网络错误")
                    || e.starts_with("读取响应失败")
                    || e.starts_with("授权响应不是 JSON");
                if !transient {
                    let _ = evt.send(Evt::Failed { context: "connect".into(), error: e });
                    return;
                }
                transient_failures += 1;
                if transient_failures >= 20 {
                    let _ = evt.send(Evt::Failed {
                        context: "connect".into(),
                        error: format!("设备授权轮询网络不可用：{e}"),
                    });
                    return;
                }
            }
        }
    }
}
