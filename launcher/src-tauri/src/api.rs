use crate::Lk;
use crate::{config::Config, AppState};
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::{de::DeserializeOwned, Serialize};
use tauri::Emitter;
use warule_proto::TokenResponse;

impl AppState {
    pub fn server(&self) -> Result<String, String> {
        self.cfg.lk().server_url.clone().ok_or_else(|| crate::config::tr("Kein Server konfiguriert", "No server configured"))
    }
    fn token(&self) -> Option<String> { self.cfg.lk().access_token.clone() }

    pub async fn refresh(&self) -> Result<(), String> {
        let _g = self.refresh_lock.lock().await;
        let (srv, rt) = {
            let c = self.cfg.lk();
            (c.server_url.clone(), c.refresh_token.clone())
        };
        let (srv, rt) = (srv.ok_or_else(|| crate::config::tr("kein Server", "No server configured"))?, rt.ok_or_else(|| crate::config::tr("nicht angemeldet", "Not signed in"))?);
        let r = self.http.post(format!("{srv}/oauth/token")).json(&serde_json::json!({"grant_type": "refresh_token", "refresh_token": rt})).send().await.map_err(|e| e.to_string())?;
        if r.status() == StatusCode::UNAUTHORIZED {
            self.clear_session();
            let _ = self.app.emit("session-expired", ());
            return Err(crate::config::tr("Sitzung abgelaufen", "Session expired"));
        }
        let t: TokenResponse = r.error_for_status().map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
        self.store_tokens(&t);
        Ok(())
    }
    pub fn store_tokens(&self, t: &TokenResponse) {
        let mut c = self.cfg.lk();
        c.access_token = Some(t.access_token.clone());
        c.refresh_token = Some(t.refresh_token.clone());
        c.username = Some(t.username.clone());
        c.is_admin = t.is_admin;
        c.save();
    }
    pub fn clear_session(&self) {
        let mut c = self.cfg.lk();
        c.access_token = None; c.refresh_token = None; c.username = None; c.is_admin = false;
        c.save();
    }

    /// Request mit Bearer; bei 401 einmal Token erneuern.
    pub async fn send(&self, build: impl Fn(&reqwest::Client, &str) -> RequestBuilder) -> Result<Response, String> {
        let srv = self.server()?;
        for attempt in 0..2 {
            let mut rb = build(&self.http, &srv).header("Accept-Language", if crate::config::is_de() { "de" } else { "en" });
            if let Some(t) = self.token() { rb = rb.bearer_auth(t); }
            let r = rb.send().await.map_err(|e| format!("{}: {e}", crate::config::tr("Server nicht erreichbar", "Server unreachable")))?;
            if r.status() == StatusCode::UNAUTHORIZED && attempt == 0 && self.cfg.lk().refresh_token.is_some() {
                self.refresh().await?;
                continue;
            }
            if !r.status().is_success() {
                let s = r.status();
                let msg = r.json::<serde_json::Value>().await.ok().and_then(|v| v["error"].as_str().map(String::from)).unwrap_or_else(|| s.to_string());
                return Err(msg);
            }
            return Ok(r);
        }
        Err("unauthorized".into())
    }
    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let p = path.to_string();
        self.send(move |c, s| c.get(format!("{s}{p}"))).await?.json().await.map_err(|e| e.to_string())
    }
    pub async fn call<B: Serialize>(&self, m: Method, path: &str, body: Option<&B>) -> Result<(), String> {
        let p = path.to_string();
        let b = body.map(|b| serde_json::to_value(b).unwrap());
        self.send(move |c, s| { let r = c.request(m.clone(), format!("{s}{p}")); match &b { Some(b) => r.json(b), None => r } }).await?;
        Ok(())
    }
    pub async fn simple(&self, m: Method, path: &str) -> Result<(), String> { self.call::<()>(m, path, None).await }
}

#[allow(dead_code)]
pub fn _cfg(_: &Config) {}
