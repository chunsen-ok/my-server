pub mod backup;
pub mod key;

use crate::config::DatabaseConfig;
use anyhow::{Context, anyhow, bail};
use chrono::Utc;
use deadpool_sqlite::rusqlite::{self, Connection, ErrorCode};
use deadpool_sqlite::{
    Config as PoolConfig, InteractError, Pool, PoolConfig as DeadpoolPoolConfig, Runtime,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use zeroize::Zeroizing;

mod embedded {
    use refinery::embed_migrations;
    embed_migrations!("./sqls");
}

fn interact_error(err: InteractError) -> anyhow::Error {
    anyhow!("数据库线程交互失败: {err}")
}

fn pool_error(err: deadpool_sqlite::PoolError) -> anyhow::Error {
    anyhow!("获取数据库连接失败: {err}")
}

/// 判断错误链中是否包含 SQLCipher 的 NOTADB —— 通常意味着密钥错误。
pub fn is_wrong_key(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<rusqlite::Error>(),
            Some(rusqlite::Error::SqliteFailure(f, _)) if f.code == ErrorCode::NotADatabase
        )
    })
}

/// 为连接附加 SQLCipher 密钥，必须在任何其他数据库操作之前调用。
fn apply_key(conn: &Connection, key: &str) -> rusqlite::Result<()> {
    conn.pragma_update(None, "key", key)
}

/// 连接级 PRAGMA 配置（与参考项目一致）。
///
/// 注意：不开启 `PRAGMA cipher_memory_security = ON`。`bundled` 系列构建启用了
/// `SQLITE_ENABLE_MEMORY_MANAGEMENT`，SQLCipher 4.14 的内存清洗路径与之冲突，
/// 可能导致写操作栈溢出。
fn configure(conn: &mut Connection) -> rusqlite::Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    conn.pragma_update(None, "cache_size", -20000)?;
    conn.pragma_update(None, "wal_autocheckpoint", 1000)?;
    Ok(())
}

#[derive(Clone)]
pub struct Db {
    pool: Pool,
    key: Arc<Zeroizing<String>>,
    path: Arc<PathBuf>,
}

impl Db {
    pub async fn open(cfg: &DatabaseConfig, key: Zeroizing<String>) -> anyhow::Result<Self> {
        let path = cfg.path.clone();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("创建数据目录失败: {}", parent.display()))?;
        }

        let pool_config = PoolConfig {
            path: path.clone(),
            pool: Some(DeadpoolPoolConfig::new(cfg.pool_size.max(1))),
        };
        let pool = pool_config
            .create_pool(Runtime::Tokio1)
            .context("创建 SQLite 连接池失败")?;

        let key = Arc::new(key);
        let backup_dir = cfg.backup_dir.clone();
        let auto_backup = cfg.auto_backup_before_migrate;
        let key_for_closure = Arc::clone(&key);

        let conn = pool.get().await.map_err(pool_error)?;
        let migration_result = conn
            .interact(move |conn| -> anyhow::Result<()> {
                apply_key(conn, key_for_closure.as_str())?;
                // 探针查询：密钥错误时在此直接返回 NOTADB，不会被 refinery 包装。
                conn.query_row("SELECT count(*) FROM sqlite_master;", (), |_| Ok(()))?;
                configure(conn)?;

                let runner = embedded::migrations::runner();
                let latest = runner
                    .get_migrations()
                    .iter()
                    .map(|m| m.version())
                    .max()
                    .unwrap_or(0);
                let history_exists: i64 = conn.query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'refinery_schema_history'",
                    (),
                    |row| row.get(0),
                )?;
                let applied = if history_exists > 0 {
                    runner
                        .get_last_applied_migration(conn)?
                        .map(|m| m.version())
                        .unwrap_or(0)
                } else {
                    0
                };

                if auto_backup && applied > 0 && applied < latest {
                    let dst = backup_dir.join(format!(
                        "pre-migrate-v{}-{}.db",
                        applied,
                        Utc::now().format("%Y%m%d%H%M%S")
                    ));
                    backup::export_encrypted(conn, &dst, key_for_closure.as_str())
                        .with_context(|| format!("迁移前备份失败: {}", dst.display()))?;
                }

                embedded::migrations::runner().run(conn)?;
                Ok(())
            })
            .await
            .map_err(interact_error)?;

        match migration_result {
            Ok(()) => Ok(Self {
                pool,
                key,
                path: Arc::new(path),
            }),
            Err(err) => {
                pool.close();
                if is_wrong_key(&err) {
                    bail!("数据库密钥错误，或数据库文件已损坏");
                }
                Err(err)
            }
        }
    }

    /// 在已附加密钥并完成连接级配置的连接上执行数据库操作。
    pub async fn interact<F, R>(&self, f: F) -> anyhow::Result<R>
    where
        F: FnOnce(&mut Connection) -> anyhow::Result<R> + Send + 'static,
        R: Send + 'static,
    {
        let conn = self.pool.get().await.map_err(pool_error)?;
        let key = Arc::clone(&self.key);
        conn.interact(move |conn| -> anyhow::Result<R> {
            apply_key(conn, key.as_str())?;
            configure(conn)?;
            f(conn)
        })
        .await
        .map_err(interact_error)?
    }

    pub fn path(&self) -> &std::path::Path {
        self.path.as_path()
    }

    pub async fn checkpoint(&self) -> anyhow::Result<()> {
        self.interact(|conn| {
            conn.query_row("PRAGMA wal_checkpoint(TRUNCATE);", (), |_| Ok(()))?;
            Ok(())
        })
        .await
    }

    pub fn close(&self) {
        self.pool.close();
    }
}

/// 在不经过连接池的情况下直接用密钥打开加密数据库（用于 rekey 等 CLI 操作）。
pub fn open_raw_encrypted(path: &std::path::Path, key: &str) -> anyhow::Result<Connection> {
    let conn =
        Connection::open(path).with_context(|| format!("打开数据库失败: {}", path.display()))?;
    apply_key(&conn, key)?;
    conn.query_row("SELECT count(*) FROM sqlite_master;", (), |_| Ok(()))
        .context("无法用给定密钥打开数据库（密钥错误或文件损坏）")?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{repository, service as auth};

    fn temp_dir(name: &str) -> PathBuf {
        let unique = format!(
            "my-server-db-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn cfg(dir: &std::path::Path) -> DatabaseConfig {
        DatabaseConfig {
            path: dir.join("my-server.db"),
            key_file: Some(dir.join("db.key")),
            backup_dir: dir.join("backups"),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn encrypted_database_requires_correct_key() {
        let dir = temp_dir("key");
        let cfg = cfg(&dir);
        let db = Db::open(&cfg, Zeroizing::new("correct-key-0123456789".into()))
            .await
            .unwrap();
        db.interact(|conn| {
            let tx = conn.transaction()?;
            repository::create_user(&tx, "alice", "hash", "Asia/Shanghai", 1)?;
            tx.commit()?;
            Ok(())
        })
        .await
        .unwrap();
        db.checkpoint().await.unwrap();
        db.close();

        // 密文文件不应包含明文用户名/表名
        let raw = std::fs::read(&cfg.path).unwrap();
        assert!(
            !raw.windows(b"alice".len()).any(|w| w == b"alice"),
            "数据库文件不应包含明文用户名"
        );
        assert!(
            !raw.windows(b"checkins".len()).any(|w| w == b"checkins"),
            "数据库文件不应包含明文表名"
        );

        // 错误密钥失败
        let err = match Db::open(&cfg, Zeroizing::new("wrong-key-0123456789".into())).await {
            Ok(_) => panic!("错误密钥不应打开数据库"),
            Err(err) => err,
        };
        assert!(
            err.to_string().contains("密钥错误"),
            "unexpected error: {err}"
        );

        // 正确密钥重新打开（迁移幂等）
        let db = Db::open(&cfg, Zeroizing::new("correct-key-0123456789".into()))
            .await
            .unwrap();
        let user = db
            .interact(|conn| Ok(repository::find_user_by_username(conn, "alice")?))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(user.username, "alice");
        db.close();
    }

    #[tokio::test]
    async fn backup_export_and_verify() {
        let dir = temp_dir("backup");
        let cfg = cfg(&dir);
        let db = Db::open(&cfg, Zeroizing::new("main-key-0123456789".into()))
            .await
            .unwrap();
        db.interact(|conn| {
            repository::create_user(conn, "alice", "hash", "UTC", 1)?;
            Ok(())
        })
        .await
        .unwrap();
        db.checkpoint().await.unwrap();

        let backup_path = dir.join("backup.db");
        db.interact({
            let dst = backup_path.clone();
            move |conn| backup::export_encrypted(conn, &dst, "backup-key-9876543210")
        })
        .await
        .unwrap();
        db.close();

        backup::verify_encrypted(&backup_path, "backup-key-9876543210", true).unwrap();
        assert!(backup::verify_encrypted(&backup_path, "main-key-0123456789", false).is_err());

        let raw = std::fs::read(&backup_path).unwrap();
        assert!(!raw.windows(5).any(|w| w == b"alice"));
    }

    #[tokio::test]
    async fn sessions_expire_and_password_change_revokes() {
        let dir = temp_dir("sessions");
        let cfg = cfg(&dir);
        let db = Db::open(&cfg, Zeroizing::new("session-key-0123456789".into()))
            .await
            .unwrap();
        let id = auth::create_user(&db, "alice", "test-password-123", "UTC")
            .await
            .unwrap();
        let (token, _) = auth::create_session(&db, id, 30).await.unwrap();
        assert!(auth::user_for_token(&db, &token).await.unwrap().is_some());
        auth::change_password(&db, "alice", "new-password-456")
            .await
            .unwrap();
        assert!(auth::user_for_token(&db, &token).await.unwrap().is_none());
        db.close();
    }
}
