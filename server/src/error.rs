use axum::{http::StatusCode, response::{IntoResponse, Response}, Json};

#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);
pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn bad(m: impl Into<String>) -> Self { Self(StatusCode::BAD_REQUEST, m.into()) }
    pub fn unauth() -> Self { Self(StatusCode::UNAUTHORIZED, "unauthorized".into()) }
    pub fn forbidden() -> Self { Self(StatusCode::FORBIDDEN, "forbidden".into()) }
    pub fn not_found() -> Self { Self(StatusCode::NOT_FOUND, "not found".into()) }
}
tokio::task_local! { pub static LANG_DE: bool; }

/// Sprache der aktuellen Anfrage (Accept-Language); Standard Englisch.
pub async fn lang_layer(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let de = req.headers().get("accept-language").and_then(|v| v.to_str().ok())
        .map(|v| v.trim().to_lowercase().starts_with("de")).unwrap_or(false);
    LANG_DE.scope(de, next.run(req)).await
}

const EN: &[(&str, &str)] = &[
    ("Benutzername: 3-24 Zeichen (a-z, 0-9, _ -)", "Username: 3-24 characters (a-z, 0-9, _ -)"),
    ("Benutzername bereits vergeben", "Username already taken"),
    ("Benutzer nicht gefunden", "User not found"),
    ("Dateityp nicht erlaubt", "File type not allowed"),
    ("DLC braucht ein existierendes Hauptspiel als Abhängigkeit", "A DLC needs an existing main game as its dependency"),
    ("Du kannst dich nicht selbst hinzufügen", "You cannot add yourself"),
    ("Eigenen Account nicht degradieren/sperren", "You cannot demote or disable your own account"),
    ("Eigenen Account nicht löschen", "You cannot delete your own account"),
    ("Keine freien IPs", "No free IP addresses"),
    ("Name fehlt", "Name is missing"),
    ("Passwort: mindestens 8 Zeichen", "Password: at least 8 characters"),
    ("Passwort zu kurz", "Password too short"),
    ("SHA-256 muss 64 Hex-Zeichen haben", "SHA-256 must have 64 hex characters"),
    ("Ungültige GameID (a-z 0-9 . _ -)", "Invalid game ID (a-z 0-9 . _ -)"),
    ("Ungültiger Einladungscode", "Invalid invitation code"),
    ("Ungültiger Unterordner", "Invalid subfolder"),
    ("Ungültiger Netzwerk-Port (z.B. 7777, tcp:7777, udp:27015)", "Invalid network port (e.g. 7777, tcp:7777, udp:27015)"),
    ("Bild zu groß", "Image too large"),
    ("Nur JPEG erlaubt", "JPEG only"),
    ("Bildgröße nicht erlaubt", "Image size not allowed"),
    ("Save zu groß", "Save file too large"),
    ("zu viele Versuche", "Too many attempts"),
    ("WireGuard deaktiviert", "WireGuard is disabled"),
    ("Datenbankfehler", "Database error"),
];

fn localize(msg: &str, de: bool) -> String {
    if de { return msg.to_string(); }
    if let Some((_, en)) = EN.iter().find(|(d, _)| *d == msg) { return (*en).to_string(); }
    if let Some(rest) = msg.strip_prefix("Ungültige URL (") {
        return format!("Invalid URL ({}: only http(s) allowed", rest.split("):").next().unwrap_or("").to_string() + ")");
    }
    msg.to_string()
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let de = LANG_DE.try_with(|d| *d).unwrap_or(false);
        (self.0, Json(serde_json::json!({"error": localize(&self.1, de)}))).into_response()
    }
}
impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!("db: {e}");
        Self(StatusCode::INTERNAL_SERVER_ERROR, "database error".into())
    }
}
impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        tracing::error!("io: {e}");
        Self(StatusCode::INTERNAL_SERVER_ERROR, "io error".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn localizes() {
        assert_eq!(localize("Ungültiger Einladungscode", false), "Invalid invitation code");
        assert_eq!(localize("Ungültiger Einladungscode", true), "Ungültiger Einladungscode");
        assert_eq!(localize("Ungültige URL (url_zip_linux): nur http(s) erlaubt", false), "Invalid URL (url_zip_linux): only http(s) allowed");
        assert_eq!(localize("invalid_grant", false), "invalid_grant");
    }
}
