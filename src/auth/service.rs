use crate::auth::User;
use crate::auth::{repository, rules};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::util::now_unix;
use anyhow::{Context, bail};
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;
use zeroize::Zeroizing;

fn argon2() -> Argon2<'static> {
    // OWASP 推荐参数：m=19456 KiB, t=2, p=1（与 argon2 crate 默认值一致，显式写出以固定基线）。
    let params = Params::new(19_456, 2, 1, None).unwrap_or_else(|_| Params::default());
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = argon2()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("密码哈希失败: {e}"))?;
    Ok(hash.to_string())
}

pub fn verify_password(hash: &str, password: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => argon2()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| {
        hash_password("dummy-password-for-timing-equalization")
            .unwrap_or_else(|_| "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHQ$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_string())
    })
}

pub fn hash_token(token: &str) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hasher.finalize().to_vec()
}

pub fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// 创建新用户（CLI 使用）。
pub async fn create_user(
    db: &Db,
    username: &str,
    password: &str,
    timezone: &str,
) -> anyhow::Result<i64> {
    let username = username.trim();
    rules::validate_username(username).map_err(|e| anyhow::anyhow!(e))?;
    rules::validate_password(password).map_err(|e| anyhow::anyhow!(e))?;
    if rules::parse_timezone(timezone).is_none() {
        bail!("时区不是合法的 IANA 时区: {timezone}");
    }

    let password = Zeroizing::new(password.to_owned());
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .context("密码哈希线程失败")??;

    let username_owned = username.to_owned();
    let timezone_owned = timezone.to_owned();
    db.interact(move |conn| {
        let tx = conn.transaction()?;
        if repository::find_user_by_username(&tx, &username_owned)?.is_some() {
            bail!("用户名已存在: {username_owned}");
        }
        let id = repository::create_user(
            &tx,
            &username_owned,
            &password_hash,
            &timezone_owned,
            now_unix(),
        )?;
        tx.commit()?;
        Ok(id)
    })
    .await
}

pub async fn change_password(db: &Db, username: &str, new_password: &str) -> anyhow::Result<()> {
    rules::validate_password(new_password).map_err(|e| anyhow::anyhow!(e))?;
    let password = Zeroizing::new(new_password.to_owned());
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .context("密码哈希线程失败")??;

    let username = username.to_owned();
    db.interact(move |conn| {
        let Some(user) = repository::find_user_by_username(conn, &username)? else {
            bail!("用户不存在: {username}");
        };
        let tx = conn.transaction()?;
        repository::update_password(&tx, user.id, &password_hash, now_unix())?;
        repository::delete_sessions_for_user(&tx, user.id)?;
        tx.commit()?;
        Ok(())
    })
    .await
}

/// 校验用户名密码；失败统一返回 `InvalidCredentials`。
pub async fn authenticate(db: &Db, username: &str, password: &str) -> AppResult<User> {
    let username_lookup = username.trim().to_owned();
    let user = db
        .interact(move |conn| Ok(repository::find_user_by_username(conn, &username_lookup)?))
        .await?;

    let password = Zeroizing::new(password.to_owned());
    let (hash, is_real) = match &user {
        Some(u) => (u.password_hash.clone(), true),
        None => (dummy_hash().to_owned(), false),
    };
    let verified = tokio::task::spawn_blocking(move || verify_password(&hash, &password))
        .await
        .unwrap_or(false);

    match (user, is_real, verified) {
        (Some(user), true, true) => Ok(user),
        _ => Err(AppError::InvalidCredentials),
    }
}

/// 生成随机会话 token，数据库仅保存 SHA-256。返回 `(token, max_age_secs)`。
pub async fn create_session(db: &Db, user_id: i64, ttl_days: i64) -> AppResult<(String, i64)> {
    let token = generate_token();
    let token_hash = hash_token(&token);
    let max_age = ttl_days.saturating_mul(86_400);
    let now = now_unix();
    let expires_at = now + max_age;
    db.interact(move |conn| {
        repository::create_session(conn, &token_hash, user_id, now, expires_at)?;
        Ok(())
    })
    .await?;
    Ok((token, max_age))
}

pub async fn user_for_token(db: &Db, token: &str) -> AppResult<Option<User>> {
    let token_hash = hash_token(token);
    let now = now_unix();
    let user = db
        .interact(move |conn| Ok(repository::find_user_by_session(conn, &token_hash, now)?))
        .await?;
    Ok(user)
}

pub async fn logout(db: &Db, token: &str) -> AppResult<()> {
    let token_hash = hash_token(token);
    db.interact(move |conn| {
        repository::delete_session(conn, &token_hash)?;
        Ok(())
    })
    .await?;
    Ok(())
}

pub async fn update_timezone(db: &Db, user_id: i64, timezone: &str) -> AppResult<()> {
    if rules::parse_timezone(timezone).is_none() {
        return Err(AppError::validation(
            "invalid_timezone",
            "时区不是合法的 IANA 时区",
        ));
    }
    let timezone = timezone.to_owned();
    db.interact(move |conn| {
        repository::update_timezone(conn, user_id, &timezone, now_unix())?;
        Ok(())
    })
    .await?;
    Ok(())
}

pub async fn purge_expired_sessions(db: &Db) -> anyhow::Result<usize> {
    let now = now_unix();
    db.interact(move |conn| Ok(repository::delete_expired_sessions(conn, now)?))
        .await
}
