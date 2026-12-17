use crate::config::AppConfig;
use crate::db::Db;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub config: Arc<AppConfig>,
    pub limiter: Arc<LoginLimiter>,
}

impl AppState {
    pub fn new(db: Db, config: AppConfig) -> Self {
        let limiter = LoginLimiter::new(
            config.security.login_max_attempts,
            Duration::from_secs(config.security.login_window_secs),
        );
        Self {
            db,
            config: Arc::new(config),
            limiter: Arc::new(limiter),
        }
    }
}

#[derive(Debug)]
pub struct LoginLimiter {
    attempts: Mutex<HashMap<String, Vec<Instant>>>,
    max_attempts: u32,
    window: Duration,
}

impl LoginLimiter {
    pub fn new(max_attempts: u32, window: Duration) -> Self {
        Self {
            attempts: Mutex::new(HashMap::new()),
            max_attempts,
            window,
        }
    }

    fn prune(map: &mut HashMap<String, Vec<Instant>>, key: &str, now: Instant, window: Duration) {
        if let Some(list) = map.get_mut(key) {
            list.retain(|t| now.duration_since(*t) < window);
            if list.is_empty() {
                map.remove(key);
            }
        }
    }

    /// 返回 `Some(retry_after_secs)` 表示已被限流。
    pub fn check(&self, keys: &[String]) -> Option<u64> {
        let now = Instant::now();
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        for key in keys {
            Self::prune(&mut map, key, now, self.window);
            if let Some(list) = map.get(key)
                && list.len() >= self.max_attempts as usize
            {
                let oldest = list.first().copied().unwrap_or(now);
                let elapsed = now.duration_since(oldest);
                let remaining = self.window.saturating_sub(elapsed);
                return Some(remaining.as_secs().max(1));
            }
        }
        None
    }

    pub fn record_failure(&self, keys: &[String]) {
        let now = Instant::now();
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        for key in keys {
            Self::prune(&mut map, key, now, self.window);
            map.entry(key.clone()).or_default().push(now);
        }
    }

    pub fn clear(&self, keys: &[String]) {
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        for key in keys {
            map.remove(key);
        }
    }
}

pub fn login_limit_keys(username: &str, ip: Option<IpAddr>) -> Vec<String> {
    let mut keys = vec![format!("u:{}", username.to_ascii_lowercase())];
    if let Some(ip) = ip {
        keys.push(format!("ip:{ip}"));
    }
    keys
}
