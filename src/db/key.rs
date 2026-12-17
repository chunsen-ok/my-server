use crate::config::DatabaseConfig;
use anyhow::{Context, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngCore;
use std::io::Write;
use zeroize::Zeroizing;

/// 加载数据库密钥：环境变量 > 密钥文件 > 首次启动自动生成（写入 key_file）。
pub fn load_or_create_key(cfg: &DatabaseConfig) -> anyhow::Result<Zeroizing<String>> {
    if let Ok(raw) = std::env::var(&cfg.key_env) {
        let value = raw.trim();
        if !value.is_empty() {
            return Ok(Zeroizing::new(value.to_string()));
        }
    }

    let Some(path) = &cfg.key_file else {
        bail!(
            "未配置数据库密钥：请设置环境变量 {} 或 database.key_file",
            cfg.key_env
        );
    };

    if path.exists() {
        check_file_permissions(path)?;
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("读取密钥文件失败: {}", path.display()))?;
        let value = content.trim();
        if value.is_empty() {
            bail!("密钥文件为空: {}", path.display());
        }
        return Ok(Zeroizing::new(value.to_string()));
    }

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("创建密钥目录失败: {}", parent.display()))?;
    }

    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let key = URL_SAFE_NO_PAD.encode(bytes);

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("创建密钥文件失败: {}", path.display()))?;
    file.write_all(key.as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()?;

    Ok(Zeroizing::new(key))
}

#[cfg(unix)]
fn check_file_permissions(path: &std::path::Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode();
    if mode & 0o077 != 0 {
        bail!(
            "密钥文件 {} 权限过宽（{:o}），请执行 chmod 600",
            path.display(),
            mode & 0o777
        );
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_file_permissions(_path: &std::path::Path) -> anyhow::Result<()> {
    Ok(())
}
