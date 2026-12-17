use anyhow::{Context, bail};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    pub security: SecurityConfig,
    pub app: AppSection,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub bind: String,
    pub static_dir: PathBuf,
    pub request_timeout_secs: u64,
    pub body_limit_bytes: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:8080".into(),
            static_dir: PathBuf::from("web"),
            request_timeout_secs: 15,
            body_limit_bytes: 16 * 1024,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct DatabaseConfig {
    pub path: PathBuf,
    pub key_env: String,
    pub key_file: Option<PathBuf>,
    pub backup_dir: PathBuf,
    pub auto_backup_before_migrate: bool,
    pub pool_size: usize,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            path: PathBuf::from("data/my-server.db"),
            key_env: "MY_SERVER_DB_KEY".into(),
            key_file: Some(PathBuf::from("data/db.key")),
            backup_dir: PathBuf::from("data/backups"),
            auto_backup_before_migrate: true,
            pool_size: 4,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct SecurityConfig {
    pub cookie_secure: bool,
    pub session_ttl_days: i64,
    pub allow_registration: bool,
    pub login_max_attempts: u32,
    pub login_window_secs: u64,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            cookie_secure: true,
            session_ttl_days: 30,
            allow_registration: false,
            login_max_attempts: 5,
            login_window_secs: 300,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct AppSection {
    pub default_timezone: String,
}

impl Default for AppSection {
    fn default() -> Self {
        Self {
            default_timezone: "Asia/Shanghai".into(),
        }
    }
}

impl AppConfig {
    /// 从 `MY_SERVER_CONFIG`（默认 `config.toml`）加载 TOML 配置，并应用少量环境变量覆盖。
    pub fn load(path: Option<&std::path::Path>) -> anyhow::Result<Self> {
        let path = match path {
            Some(p) => p.to_path_buf(),
            None => std::env::var("MY_SERVER_CONFIG")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("config.toml")),
        };

        let mut cfg = if path.exists() {
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("读取配置文件失败: {}", path.display()))?;
            toml::from_str::<AppConfig>(&text)
                .with_context(|| format!("解析配置文件失败: {}", path.display()))?
        } else {
            AppConfig::default()
        };

        apply_env_overrides(&mut cfg)?;
        validate(&cfg)?;
        Ok(cfg)
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn apply_env_overrides(cfg: &mut AppConfig) -> anyhow::Result<()> {
    if let Some(v) = env_non_empty("MY_SERVER_BIND") {
        cfg.server.bind = v;
    }
    if let Some(v) = env_non_empty("MY_SERVER_STATIC_DIR") {
        cfg.server.static_dir = PathBuf::from(v);
    }
    if let Some(v) = env_non_empty("MY_SERVER_DB_PATH") {
        cfg.database.path = PathBuf::from(v);
    }
    if let Some(v) = env_non_empty("MY_SERVER_KEY_FILE") {
        cfg.database.key_file = Some(PathBuf::from(v));
    }
    if let Some(v) = env_non_empty("MY_SERVER_BACKUP_DIR") {
        cfg.database.backup_dir = PathBuf::from(v);
    }
    if let Some(v) = env_non_empty("MY_SERVER_POOL_SIZE") {
        cfg.database.pool_size = v.parse().context("MY_SERVER_POOL_SIZE 必须是整数")?;
    }
    if let Some(v) = env_non_empty("MY_SERVER_COOKIE_SECURE") {
        cfg.security.cookie_secure =
            parse_bool(&v).context("MY_SERVER_COOKIE_SECURE 必须是 true/false")?;
    }
    if let Some(v) = env_non_empty("MY_SERVER_ALLOW_REGISTRATION") {
        cfg.security.allow_registration =
            parse_bool(&v).context("MY_SERVER_ALLOW_REGISTRATION 必须是 true/false")?;
    }
    if let Some(v) = env_non_empty("MY_SERVER_DEFAULT_TIMEZONE") {
        cfg.app.default_timezone = v;
    }
    Ok(())
}

fn parse_bool(value: &str) -> anyhow::Result<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => bail!("无法解析布尔值: {other}"),
    }
}

fn validate(cfg: &AppConfig) -> anyhow::Result<()> {
    if cfg.database.pool_size == 0 || cfg.database.pool_size > 32 {
        bail!("database.pool_size 必须在 1..=32 之间");
    }
    if cfg.security.session_ttl_days <= 0 {
        bail!("security.session_ttl_days 必须大于 0");
    }
    if cfg.security.login_max_attempts == 0 || cfg.security.login_window_secs == 0 {
        bail!("security.login_max_attempts / login_window_secs 必须大于 0");
    }
    if cfg.server.body_limit_bytes < 1024 {
        bail!("server.body_limit_bytes 至少为 1024");
    }
    if cfg.fail_default_timezone().is_none() {
        bail!("app.default_timezone 不是合法的 IANA 时区");
    }
    Ok(())
}

impl AppConfig {
    fn fail_default_timezone(&self) -> Option<()> {
        self.app
            .default_timezone
            .parse::<chrono_tz::Tz>()
            .ok()
            .map(|_| ())
    }
}
