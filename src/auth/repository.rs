use deadpool_sqlite::rusqlite::{self, Connection, OptionalExtension, params};

#[derive(Debug, Clone)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    pub timezone: String,
}

fn row_to_user(row: &rusqlite::Row<'_>) -> rusqlite::Result<User> {
    Ok(User {
        id: row.get(0)?,
        username: row.get(1)?,
        password_hash: row.get(2)?,
        timezone: row.get(3)?,
    })
}

pub fn find_user_by_username(conn: &Connection, username: &str) -> rusqlite::Result<Option<User>> {
    conn.query_row(
        "SELECT id, username, password_hash, timezone FROM users WHERE username = ?1",
        params![username],
        row_to_user,
    )
    .optional()
}

/// 创建平台用户。各应用的数据按 `user_id` 隔离，应用私有表不需要在此初始化。
pub fn create_user(
    conn: &Connection,
    username: &str,
    password_hash: &str,
    timezone: &str,
    now: i64,
) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO users (username, password_hash, timezone, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4)",
        params![username, password_hash, timezone, now],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn update_password(
    conn: &Connection,
    user_id: i64,
    password_hash: &str,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE users SET password_hash = ?2, updated_at = ?3 WHERE id = ?1",
        params![user_id, password_hash, now],
    )?;
    Ok(())
}

pub fn update_timezone(
    conn: &Connection,
    user_id: i64,
    timezone: &str,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE users SET timezone = ?2, updated_at = ?3 WHERE id = ?1",
        params![user_id, timezone, now],
    )?;
    Ok(())
}

pub fn create_session(
    conn: &Connection,
    token_hash: &[u8],
    user_id: i64,
    now: i64,
    expires_at: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at, last_used_at)
         VALUES (?1, ?2, ?3, ?4, ?3)",
        params![token_hash, user_id, now, expires_at],
    )?;
    Ok(())
}

pub fn find_user_by_session(
    conn: &Connection,
    token_hash: &[u8],
    now: i64,
) -> rusqlite::Result<Option<User>> {
    let user = conn
        .query_row(
            "SELECT u.id, u.username, u.password_hash, u.timezone
             FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1 AND s.expires_at > ?2",
            params![token_hash, now],
            row_to_user,
        )
        .optional()?;
    if user.is_some() {
        conn.execute(
            "UPDATE sessions SET last_used_at = ?2 WHERE token_hash = ?1",
            params![token_hash, now],
        )?;
    }
    Ok(user)
}

pub fn delete_session(conn: &Connection, token_hash: &[u8]) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM sessions WHERE token_hash = ?1",
        params![token_hash],
    )?;
    Ok(())
}

pub fn delete_sessions_for_user(conn: &Connection, user_id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sessions WHERE user_id = ?1", params![user_id])?;
    Ok(())
}

pub fn delete_expired_sessions(conn: &Connection, now: i64) -> rusqlite::Result<usize> {
    conn.execute("DELETE FROM sessions WHERE expires_at <= ?1", params![now])
}
