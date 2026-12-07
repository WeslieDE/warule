use sqlx::{sqlite::SqliteConnectOptions, SqlitePool};
use std::str::FromStr;

pub async fn init(data_dir: &str) -> anyhow::Result<SqlitePool> {
    std::fs::create_dir_all(data_dir)?;
    let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}/warule.db", data_dir))?
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal);
    let pool = SqlitePool::connect_with(opts).await?;
    for stmt in SCHEMA.split(";\n\n") {
        let s = stmt.trim();
        if !s.is_empty() {
            sqlx::query(s).execute(&pool).await?;
        }
    }
    // Migrationen (idempotent): externe URLs nur für die Spiel-ZIPs
    for col in ["ext_zip_windows", "ext_zip_linux", "ext_sha_windows", "ext_sha_linux"] {
        let _ = sqlx::query(&format!("ALTER TABLE games ADD COLUMN {col} TEXT")).execute(&pool).await;
    }
    for col in ["ext_size_windows", "ext_size_linux"] {
        let _ = sqlx::query(&format!("ALTER TABLE games ADD COLUMN {col} INTEGER")).execute(&pool).await;
    }
    let _ = sqlx::query("ALTER TABLE games ADD COLUMN icon_file TEXT").execute(&pool).await;
    let _ = sqlx::query("ALTER TABLE games ADD COLUMN screenshot_paths TEXT NOT NULL DEFAULT ''").execute(&pool).await;
    let _ = sqlx::query("ALTER TABLE games ADD COLUMN net_ports TEXT NOT NULL DEFAULT ''").execute(&pool).await;
    Ok(pool)
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS users (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  username TEXT NOT NULL UNIQUE COLLATE NOCASE,
  pass_hash TEXT NOT NULL,
  is_admin INTEGER NOT NULL DEFAULT 0,
  disabled INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS invites (
  code TEXT PRIMARY KEY,
  created_by INTEGER NOT NULL,
  created_at INTEGER NOT NULL,
  used_by INTEGER,
  used_at INTEGER
);

CREATE TABLE IF NOT EXISTS oauth_codes (
  code_hash TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL,
  challenge TEXT NOT NULL,
  redirect_uri TEXT NOT NULL,
  expires_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  kind TEXT NOT NULL DEFAULT 'oauth',
  access_hash TEXT NOT NULL UNIQUE,
  access_exp INTEGER NOT NULL,
  refresh_hash TEXT NOT NULL UNIQUE,
  last_used INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS files (
  hash TEXT PRIMARY KEY,
  mime TEXT NOT NULL,
  size INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS games (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  kind TEXT NOT NULL DEFAULT 'game',
  dependency TEXT,
  save_path TEXT NOT NULL DEFAULT '',
  exe_windows TEXT NOT NULL DEFAULT '',
  exe_linux TEXT NOT NULL DEFAULT '',
  install_subdir TEXT NOT NULL DEFAULT '',
  version TEXT NOT NULL DEFAULT '1.0',
  background_file TEXT,
  trailer_file TEXT,
  zip_windows TEXT,
  zip_linux TEXT,
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS game_screenshots (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  file TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS friendships (
  requester INTEGER NOT NULL,
  addressee INTEGER NOT NULL,
  accepted INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (requester, addressee)
);

CREATE TABLE IF NOT EXISTS wishlist (
  user_id INTEGER NOT NULL,
  game_id TEXT NOT NULL,
  PRIMARY KEY (user_id, game_id)
);

CREATE TABLE IF NOT EXISTS playtime (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  user_id INTEGER NOT NULL,
  game_id TEXT NOT NULL,
  seconds INTEGER NOT NULL,
  reported_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS saves (
  user_id INTEGER NOT NULL,
  game_id TEXT NOT NULL,
  hash TEXT NOT NULL,
  size INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (user_id, game_id)
);

CREATE TABLE IF NOT EXISTS screenshots (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  game_id TEXT NOT NULL,
  hash TEXT NOT NULL,
  size INTEGER NOT NULL,
  width INTEGER NOT NULL,
  height INTEGER NOT NULL,
  taken_at INTEGER NOT NULL,
  created_at INTEGER NOT NULL,
  UNIQUE (user_id, hash)
);

CREATE INDEX IF NOT EXISTS idx_screenshots_game ON screenshots(game_id, taken_at);

CREATE TABLE IF NOT EXISTS activity (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  game_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  ref_id INTEGER,
  value INTEGER,
  created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_activity_game ON activity(game_id, created_at);

CREATE TABLE IF NOT EXISTS wg_peers (
  user_id INTEGER PRIMARY KEY,
  public_key TEXT NOT NULL,
  ip TEXT NOT NULL UNIQUE
)
"#;
