use crate::config::Config;
use sqlx::SqlitePool;
use std::{collections::HashMap, sync::Arc, time::Instant};
use tokio::sync::{mpsc, Mutex};
use warule_proto::WsServer;

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub cfg: Arc<Config>,
    pub hub: Arc<Hub>,
    pub login_fails: Arc<Mutex<HashMap<String, (u32, Instant)>>>,
    pub wg_pubkey: Arc<String>,
}

pub struct Conn {
    pub id: u64,
    pub tx: mpsc::UnboundedSender<WsServer>,
    pub game: Option<String>,
}

#[derive(Default)]
pub struct Hub {
    pub conns: Mutex<HashMap<i64, Vec<Conn>>>,
    pub next_id: std::sync::atomic::AtomicU64,
}
