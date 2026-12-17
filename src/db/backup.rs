use anyhow::{Context, bail};
use deadpool_sqlite::rusqlite::Connection;
use std::path::Path;

fn sql_quote(value: &str) -> String {
    value.replace('\'', "''")
}

/// 用 SQLCipher 的 `sqlcipher_export` 把当前连接里的加密数据库导出
/// 为使用 `key` 加密的新文件（可用另一把备份密钥）。
pub fn export_encrypted(conn: &Connection, dst: &Path, key: &str) -> anyhow::Result<()> {
    if dst.exists() {
        bail!("备份目标已存在: {}", dst.display());
    }
    if let Some(parent) = dst.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("创建备份目录失败: {}", parent.display()))?;
    }

    let dst_sql = sql_quote(&dst.to_string_lossy());
    let key_sql = sql_quote(key);
    conn.execute_batch(&format!(
        "ATTACH DATABASE '{dst_sql}' AS backup KEY '{key_sql}';"
    ))
    .context("附加备份数据库失败")?;

    let export_result = conn
        .execute_batch("SELECT sqlcipher_export('backup');")
        .context("sqlcipher_export 导出失败");
    let detach_result = conn.execute_batch("DETACH DATABASE backup;");

    export_result?;
    detach_result.context("分离备份数据库失败")?;
    Ok(())
}

/// 打开加密数据库文件并做探针/完整性检查（用于验证备份与换钥）。
pub fn verify_encrypted(path: &Path, key: &str, integrity: bool) -> anyhow::Result<()> {
    let conn =
        Connection::open(path).with_context(|| format!("打开数据库失败: {}", path.display()))?;
    conn.pragma_update(None, "key", key)?;
    let _: i64 = conn
        .query_row("SELECT count(*) FROM sqlite_master;", (), |row| row.get(0))
        .context("无法用给定密钥打开数据库（密钥错误或文件损坏）")?;
    if integrity {
        let result: String = conn.query_row("PRAGMA integrity_check;", (), |row| row.get(0))?;
        if result != "ok" {
            bail!("数据库完整性检查失败: {result}");
        }
    }
    Ok(())
}
