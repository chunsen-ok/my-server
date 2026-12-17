mod api;
mod apps;
mod auth;
mod config;
mod db;
mod error;
mod middleware;
mod state;
mod util;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use config::AppConfig;
use db::{Db, backup, key};
use state::AppState;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tracing_subscriber::EnvFilter;
use zeroize::Zeroizing;

#[derive(Parser, Debug)]
#[command(name = "my-server", version, about = "my-server · 个人多应用后端")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// 启动 HTTP 服务
    Serve,
    /// 打开数据库并执行迁移
    Migrate,
    /// 用户管理
    User {
        #[command(subcommand)]
        command: UserCommand,
    },
    /// 数据库维护
    Db {
        #[command(subcommand)]
        command: DbCommand,
    },
}

#[derive(Subcommand, Debug)]
enum UserCommand {
    /// 创建用户
    Create {
        username: String,
        /// IANA 时区（默认取配置 app.default_timezone）
        #[arg(long)]
        timezone: Option<String>,
    },
    /// 修改密码（同时吊销该用户所有会话）
    Passwd { username: String },
}

#[derive(Subcommand, Debug)]
enum DbCommand {
    /// 导出使用独立备份密钥加密的数据库副本
    Backup { output: PathBuf },
    /// 轮换数据库密钥（新密钥来自环境变量 MY_SERVER_DB_KEY_NEW）
    Rekey,
    /// 打开数据库并执行完整性检查
    Check,
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,my_server=debug,tower_http=info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

fn read_password_env() -> Option<Zeroizing<String>> {
    std::env::var("MY_SERVER_PASSWORD")
        .ok()
        .filter(|v| !v.is_empty())
        .map(Zeroizing::new)
}

fn prompt_password_confirm(prompt: &str) -> anyhow::Result<Zeroizing<String>> {
    if let Some(value) = read_password_env() {
        return Ok(value);
    }
    let first = Zeroizing::new(rpassword::prompt_password(format!("{prompt}: "))?);
    let second = Zeroizing::new(rpassword::prompt_password("再次输入密码: ")?);
    if first.as_str() != second.as_str() {
        bail!("两次输入的密码不一致");
    }
    Ok(first)
}

async fn open_db() -> anyhow::Result<(AppConfig, Db)> {
    let cfg = AppConfig::load(None)?;
    let key = key::load_or_create_key(&cfg.database)?;
    let db = Db::open(&cfg.database, key).await?;
    Ok((cfg, db))
}

async fn cmd_user(command: UserCommand) -> anyhow::Result<()> {
    let (cfg, db) = open_db().await?;
    match command {
        UserCommand::Create { username, timezone } => {
            let tz = timezone.unwrap_or(cfg.app.default_timezone.clone());
            let password = prompt_password_confirm("设置密码（至少 8 位）")?;
            let id = auth::service::create_user(&db, &username, &password, &tz).await?;
            println!("已创建用户 {username}（id={id}, timezone={tz}）");
        }
        UserCommand::Passwd { username } => {
            let password = prompt_password_confirm("设置新密码（至少 8 位）")?;
            auth::service::change_password(&db, &username, &password).await?;
            println!("已更新 {username} 的密码，并吊销其所有会话");
        }
    }
    db.checkpoint().await.ok();
    Ok(())
}

async fn cmd_db(command: DbCommand) -> anyhow::Result<()> {
    match command {
        DbCommand::Backup { output } => {
            let (cfg, db) = open_db().await?;
            let backup_key = std::env::var("MY_SERVER_BACKUP_KEY")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| {
                    anyhow::anyhow!("必须通过环境变量 MY_SERVER_BACKUP_KEY 提供备份密钥")
                })?;
            let backup_key = Zeroizing::new(backup_key);
            let dst = output.clone();
            if dst.exists() {
                bail!("备份目标已存在: {}", dst.display());
            }
            let key_for_export = backup_key.clone();
            db.interact(move |conn| backup::export_encrypted(conn, &dst, key_for_export.as_str()))
                .await?;
            backup::verify_encrypted(&output, backup_key.as_str(), true).context("备份校验失败")?;
            println!("备份已导出并校验通过: {}", output.display());
            drop(cfg);
            db.checkpoint().await.ok();
        }
        DbCommand::Check => {
            let (_cfg, db) = open_db().await?;
            let result = db
                .interact(|conn| {
                    let result: String =
                        conn.query_row("PRAGMA integrity_check;", (), |row| row.get(0))?;
                    Ok(result)
                })
                .await?;
            if result != "ok" {
                bail!("完整性检查失败: {result}");
            }
            println!("数据库完整性检查通过: {}", db.path().display());
            db.checkpoint().await.ok();
        }
        DbCommand::Rekey => {
            let cfg = AppConfig::load(None)?;
            let new_key = std::env::var("MY_SERVER_DB_KEY_NEW")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .ok_or_else(|| {
                    anyhow::anyhow!("必须通过环境变量 MY_SERVER_DB_KEY_NEW 提供新密钥")
                })?;
            let new_key = Zeroizing::new(new_key);

            let env_key_set = std::env::var(&cfg.database.key_env)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .is_some();
            let old_key = key::load_or_create_key(&cfg.database)?;

            let path = cfg.database.path.clone();
            let old_key_raw = old_key.as_str().to_owned();
            let new_key_raw = new_key.as_str().to_owned();
            let path_for_task = path.clone();
            tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
                let conn = db::open_raw_encrypted(&path_for_task, &old_key_raw)?;
                conn.query_row("PRAGMA wal_checkpoint(TRUNCATE);", (), |_| Ok(()))?;
                conn.pragma_update(None, "rekey", new_key_raw.as_str())?;
                backup::verify_encrypted(&path_for_task, &new_key_raw, true)
                    .context("换钥后校验失败")?;
                Ok(())
            })
            .await
            .context("换钥线程失败")??;

            if env_key_set {
                println!(
                    "数据库已使用 MY_SERVER_DB_KEY_NEW 重新加密；请更新环境变量中的密钥并重启服务"
                );
            } else if let Some(key_file) = &cfg.database.key_file {
                write_key_file_atomic(key_file, &new_key)?;
                println!("数据库已重新加密，新密钥已写入 {}", key_file.display());
            } else {
                println!("数据库已使用新密钥重新加密；请更新部署配置中的密钥");
            }
        }
    }
    Ok(())
}

fn write_key_file_atomic(path: &Path, key: &str) -> anyhow::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("key.tmp");
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&tmp)
            .with_context(|| format!("写入临时密钥文件失败: {}", tmp.display()))?;
        use std::io::Write;
        file.write_all(key.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path).with_context(|| format!("替换密钥文件失败: {}", path.display()))?;
    Ok(())
}

async fn cmd_serve() -> anyhow::Result<()> {
    let (cfg, db) = open_db().await?;
    if let Err(err) = auth::service::purge_expired_sessions(&db).await {
        tracing::warn!(error = ?err, "清理过期会话失败");
    }

    let bind_addr = cfg.server.bind.clone();
    let static_dir = cfg.server.static_dir.clone();
    let state = AppState::new(db, cfg);
    let cleanup_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(3600));
        interval.tick().await;
        loop {
            interval.tick().await;
            if let Err(err) = auth::service::purge_expired_sessions(&cleanup_state.db).await {
                tracing::warn!(error = ?err, "定时清理过期会话失败");
            }
        }
    });

    let router = api::build_router(state.clone());
    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .with_context(|| format!("监听地址失败: {bind_addr}"))?;
    tracing::info!(
        bind = %bind_addr,
        db = %state.db.path().display(),
        static_dir = %static_dir.display(),
        "my-server 已启动"
    );

    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .context("HTTP 服务异常退出")?;

    if let Err(err) = state.db.checkpoint().await {
        tracing::warn!(error = ?err, "停机 WAL checkpoint 失败");
    }
    state.db.close();
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("收到退出信号，正在优雅停机…");
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();
    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => cmd_serve().await,
        Command::Migrate => {
            let (_cfg, db) = open_db().await?;
            println!("数据库已迁移到最新版本: {}", db.path().display());
            db.checkpoint().await.ok();
            Ok(())
        }
        Command::User { command } => cmd_user(command).await,
        Command::Db { command } => cmd_db(command).await,
    }
}
