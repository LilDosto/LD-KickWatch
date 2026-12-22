use crate::error::AppError;
use serde::{Deserialize, Serialize};

/// Kick account snapshot shown across the UI. The bearer token itself never
/// leaves the backend.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct KickProfile {
    pub id: i64,
    pub username: String,
    pub avatar_url: String,
}

/// Everything the authenticated request engine needs to look like the real
/// browser session (Cloudflare `cf_clearance`, session token, CSRF token).
#[derive(Debug, Clone, Default)]
pub struct KickAuthContext {
    pub token: String,
    pub cookie_header: String,
    pub xsrf_token: String,
    pub user_agent: String,
}

impl KickAuthContext {
    pub fn is_authenticated(&self) -> bool {
        !self.token.is_empty()
    }
}

/// Percent-decodes a cookie value (Kick stores the bearer token URL-encoded,
/// so `%7C` must become `|` before it can be used as `Authorization: Bearer …`).
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                out.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
        }
        out.push(byte);
        index += 1;
    }

    String::from_utf8_lossy(&out).to_string()
}

/// Extracts and normalises the bearer token from a raw cookie value or a pasted
/// token. Accepts `Bearer ` prefixes, URL-encoded pipes and surrounding quotes.
pub fn normalize_session_token(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim();
    let without_prefix = trimmed
        .strip_prefix("Bearer ")
        .or_else(|| trimmed.strip_prefix("bearer "))
        .unwrap_or(trimmed);
    percent_decode(without_prefix).trim().to_string()
}

pub fn find_cookie<'a>(cookies: &'a [(String, String)], name: &str) -> Option<&'a str> {
    cookies
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// Builds the `Cookie:` header from the cookie jar snapshot.
pub fn cookie_header(cookies: &[(String, String)]) -> String {
    cookies
        .iter()
        .filter(|(name, value)| !name.is_empty() && !value.is_empty())
        .map(|(name, value)| format!("{}={}", name, value))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Converts `:emoteName:` shortcuts into Kick's wire format
/// `[emote:ID:NAME]` using the channel emote map.
pub fn format_emotes(input: &str, emotes: &[(String, String)]) -> String {
    if emotes.is_empty() {
        return input.to_string();
    }

    input
        .split_whitespace()
        .map(|word| {
            if word.len() > 2 && word.starts_with(':') && word.ends_with(':') {
                let name = &word[1..word.len() - 1];
                if let Some((id, canonical)) = emotes
                    .iter()
                    .find(|(emote_name, _)| emote_name.eq_ignore_ascii_case(name))
                {
                    return format!("[emote:{}:{}]", id, canonical);
                }
            }
            word.to_string()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn profile_from_json(payload: &str) -> Result<KickProfile, AppError> {
    let value: serde_json::Value = serde_json::from_str(payload)
        .map_err(|_| AppError::General("Kick kullanıcı yanıtı okunamadı".to_string()))?;

    let user = value.get("user").unwrap_or(&value);
    let id = user
        .get("id")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| AppError::General("Kick kullanıcı kimliği bulunamadı".to_string()))?;
    let username = user
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("kick-user")
        .to_string();
    let avatar_url = user
        .get("profile_pic")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    Ok(KickProfile {
        id,
        username,
        avatar_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent_encoded_session_token() {
        assert_eq!(
            normalize_session_token("%7Cabc%7Cdef%2Bghi%3D"),
            "|abc|def+ghi="
        );
        assert_eq!(normalize_session_token("Bearer 12345%7Ctoken"), "12345|token");
        assert_eq!(normalize_session_token("\"12345|token\""), "12345|token");
    }

    #[test]
    fn builds_cookie_header() {
        let cookies = vec![
            ("session_token".to_string(), "abc".to_string()),
            ("XSRF-TOKEN".to_string(), "xyz".to_string()),
        ];
        assert_eq!(cookie_header(&cookies), "session_token=abc; XSRF-TOKEN=xyz");
        assert_eq!(find_cookie(&cookies, "xsrf-token"), Some("xyz"));
    }

    #[test]
    fn formats_emote_shortcuts() {
        let emotes = vec![
            ("KEKW".to_string(), "KEKW".to_string()),
            ("catJAM".to_string(), "catJAM".to_string()),
        ];
        assert_eq!(
            format_emotes("hello :kekw: world", &emotes),
            "hello [emote:KEKW:KEKW] world"
        );
        assert_eq!(format_emotes("plain text", &emotes), "plain text");
    }

    #[test]
    fn parses_profile_payload() {
        let profile =
            profile_from_json(r#"{"id": 42, "username": "tester", "profile_pic": "https://x/y.png"}"#)
                .expect("profile");
        assert_eq!(profile.id, 42);
        assert_eq!(profile.username, "tester");
        assert_eq!(profile.avatar_url, "https://x/y.png");

        let nested = profile_from_json(r#"{"user": {"id": 7, "username": "n"}}"#).expect("nested");
        assert_eq!(nested.id, 7);
    }
}
