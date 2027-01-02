//! User-facing wording for Feishu Open Platform errors.

/// Turns raw Open Platform errors into short user-facing phrases for background refreshes;
/// the full error goes to stderr for debugging. Raw HTTP/code text is never shown in the UI.
pub fn friendly_error(context: &str, error: &str) -> String {
    let e = error.to_ascii_lowercase();
    let no_permission = e.contains("dept authority")
        || e.contains("user authority")
        || e.contains("40004")
        || e.contains("41050")
        || e.contains("403")
        || e.contains("permission")
        || e.contains("230027")
        || e.contains("无权限");
    let network = e.contains("网络")
        || e.contains("connection")
        || e.contains("timed out")
        || e.contains("timeout")
        || e.contains("os error")
        || e.contains("dns");
    let token = e.contains("99991663")
        || e.contains("99991664")
        || e.contains("99991668")
        || e.contains("invalid access token")
        || e.contains("token");
    match context {
        "contacts" => {
            if no_permission {
                "通讯录不可用：当前应用未开通通讯录权限".to_string()
            } else if network {
                "网络不稳定，通讯录稍后自动重试".to_string()
            } else {
                "通讯录暂时不可用，稍后自动重试".to_string()
            }
        }
        "chats" => {
            if token {
                "登录状态已失效，请重新登录".to_string()
            } else if network {
                "网络不稳定，会话列表稍后自动重试".to_string()
            } else {
                "会话列表暂不可用，稍后自动重试".to_string()
            }
        }
        "messages" => {
            if no_permission {
                "消息不可用：当前应用未开通消息读取权限".to_string()
            } else if network {
                "网络不稳定，消息稍后自动重试".to_string()
            } else {
                "消息暂时不可用，稍后自动重试".to_string()
            }
        }
        "send" => {
            // Sending as the logged-in user is a permission of its own; enabling it after the
            // login does not change the token, so the user has to log in again.
            if e.contains("send_as_user") {
                "发送失败：当前登录未获「以用户身份发消息」授权（im:message.send_as_user），应用开通该权限后需重新登录".to_string()
            } else if no_permission {
                "发送失败：当前应用未开通发送消息权限".to_string()
            } else if network {
                "发送失败：网络不稳定，请重试".to_string()
            } else {
                "发送失败，请稍后重试".to_string()
            }
        }
        _ => {
            if network {
                "网络不稳定，请稍后重试".to_string()
            } else {
                "操作未完成，请稍后重试".to_string()
            }
        }
    }
}
