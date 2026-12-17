# 撑住（Pushup）应用设计与技术选型

> 状态：设计稿 v1（已按此实现，实现细节以 README 与代码为准）  
> 范围：my-server 平台下的第一个应用 —— 每日俯卧撑打卡。平台共享账号、会话、数据库加密、迁移与部署；pushup 私有代码位于 `src/apps/pushup/` 与 `web/pushup/`。  
> 前端保持「无构建步骤、原生 HTML/CSS/JS」的约束，由后端同源托管。

---

## 1. 现状与目标

### 1.1 现有原型

`web/` 是一个 390px 优先的移动端应用：

- **今日**：一键打卡（完成个数 = 当前每日目标）、撤销、每日目标设置（10–100，默认 30）。
- **记录**：月历查看/补记/修改历史日期（个数 5–200），按月汇总、周节奏柱状图。
- **成就**：连续天数、最佳连续、累计数据、6 枚徽章的解锁进度。
- 数据全部在内存中：`state = { goal, records: { "YYYY-MM-DD": { reps } } }`，刷新后恢复演示种子数据（最近 68 天）。
- 所有统计（连续天数、最佳连续、月汇总、徽章）由前端纯函数 `calcXxx` / `getBadges` 计算。

### 1.2 需要补齐的能力

1. **持久化**：刷新/换设备不丢数据，去掉演示种子。
2. **账号与会话**：数据属于具体用户；未登录不可读写。
3. **数据库加密**：静态数据（磁盘文件、WAL、备份）被窃取时不可读。
4. **数据库迁移**：版本化 schema 演进，升级失败可回滚/恢复。
5. **接口化**：后端为唯一数据源，前端保留现有交互与动效，改为异步读写 + 失败回滚。
6. **可部署**：单二进制 + 数据目录 + 配置文件，支持反向代理 TLS、备份、密钥轮换。

### 1.3 非目标（当前阶段）

- 社交/排行榜、原生 App、推送通知、第三方登录。
- 多实例水平扩展、读写分离（单机 SQLite 足够）。
- 端到端加密（服务端需要读取数据做校验/统计，不属于本方案威胁模型）。

---

## 2. 技术选型

| 领域 | 选型 | 理由 | 备选与取舍 |
| --- | --- | --- | --- |
| 语言/运行时 | Rust 2024 + Tokio | 内存安全、单二进制部署；用户其他项目已用 Tokio | — |
| Web 框架 | `axum` 0.8 | 与 Tower 生态无缝、类型安全提取器、静态文件/中间件成熟；与仓库内其他项目一致 | `actix-web` 亦可，但中间件与测试便利性略逊 |
| 静态资源 | `tower-http::services::ServeDir` + fallback | 直接托管 `web/`，无需构建链；开发改前端即生效 | `rust-embed` 打成单文件可作为后续可选特性 |
| 数据库 | SQLite（SQLCipher 4 加密） | 单用户/家庭规模、嵌入式零运维、事务完整、备份即文件 | PostgreSQL + 应用层加密：运维重；纯内存/KV：查询与迁移成本高 |
| DB 访问 | `deadpool-sqlite` 0.14（features: `bundled-sqlcipher`；如需 rusqlite 的 backup/blob/session 等扩展 API 再加 `bundled-full`，内置 rusqlite 0.40 / libsqlite3-sys 0.38） | 与 `rust-qt-bridge` 相同的已验证组合；SQLCipher 与 SQLite 编译进二进制，OpenSSL 动态链接 Debian 系统库以随 `apt` 获得安全更新；异步池 + `interact` 阻塞闭包，每次取连接后注入 `PRAGMA key` 与连接级 PRAGMA | `sqlx`：异步、编译期 SQL 检查，但与 SQLCipher 的 C feature 整合脆弱；`tokio-rusqlite`：单连接 actor，小数据量够用但并发读不如池 |
| 迁移 | `refinery` 0.10（features: `rusqlite`），`sqls/V{n}__name.sql` + `embed_migrations!` | 与参考项目一致；纯 SQL 编译期嵌入，版本/校验和记录在 `refinery_schema_history` 表，每个迁移在事务中执行 | `rusqlite_migration`：也不差，但参考项目已用 refinery；`sqlx::migrate!` 绑定 sqlx |
| 密码哈希 | `argon2` 0.5（Argon2id） | OWASP 推荐参数 `m=19456KiB, t=2, p=1`；自带盐与 PHC 编码 | bcrypt 有 72 字节截断；scrypt 参数调优不直观 |
| 会话 | 服务端随机会话 + 数据库存 SHA-256 哈希 + HttpOnly Cookie | 可即时吊销、可限设备、无需 JWT 密钥管理；Cookie 由浏览器自动处理且防 XSS 读取 | JWT：无法撤销、需额外黑名单；`tower-sessions`：可以，但自定义表更可控且便于测试 |
| 日期时间 | `chrono` + `chrono-tz` | 用户时区（IANA）决定「今天」与连续天数；数据库仅存 `YYYY-MM-DD` 日历日 | 只用 UTC 会在东八区早晚出现日期错乱 |
| 配置/CLI | `toml` + 少量 `MY_SERVER_*` 环境变量覆盖 + `clap` 4 | 配置简单可预测（实际实现改用 toml 直接反序列化，避免嵌套环境变量映射歧义）；密钥只走环境变量/密钥文件，不进配置文件 | `config` crate（可选） |
| 日志 | `tracing` + `tracing-subscriber` | 结构化日志，与 axum/tower-http 原生集成；禁止记录密钥与请求体 | — |
| 错误 | `thiserror`（库/领域）+ `anyhow`（启动期） | 领域错误可映射为 HTTP problem+json | — |
| 安全辅助 | `rand`(OsRng)、`sha2`、`hex`/`base64`、`secrecy`、`zeroize`、`subtle` | 密钥不泄漏到 Debug/日志，比较恒定时间，敏感内存清零（参考项目用 `Zeroizing<String>` 持有会话口令） | — |
| 前端 HTTP | 原生 `fetch`，新增 `web/pushup/api.js` | 保持无构建、无依赖 | — |

**依赖声明（对齐 `rust-qt-bridge/Cargo.toml`）**：

```toml
edition = "2024"
refinery = { version = "0.10", features = ["rusqlite"] }
deadpool-sqlite = { version = "0.14", features = ["bundled-sqlcipher"] }
zeroize = "1"
```

（参考项目写的是 `["bundled-full", "bundled-sqlcipher"]`：`bundled-full` 只额外打开 rusqlite 的 backup/blob/session 等 Rust 侧 API，不影响 SQLCipher；本项目用 SQL `sqlcipher_export` 做备份，默认不需要它。需要时加上无妨。）

版本锁定：`deadpool-sqlite 0.14.0` → `rusqlite 0.40.2` → `libsqlite3-sys 0.38.2`，`refinery 0.10.0`（`refinery-core 0.10.1`）。`Cargo.lock` 提交入库。

### 2.1 SQLCipher 工具链与 `bundled-full` 注意事项

参考项目在本地 Windows MSVC 上已成功构建同一组合，构建产物可见两个关键点：

1. **加密库链接**：`bundled-sqlcipher`（非 vendored）编译 SQLCipher amalgamation，并动态链接 OpenSSL 的 `libcrypto`（Windows 上由 `libsqlite3-sys/build.rs` 输出 `cargo:rustc-link-lib=dylib=libcrypto`，Linux 输出 `cargo:rustc-link-lib=dylib=crypto`）。Windows 构建机需设置 `OPENSSL_DIR`（或 `OPENSSL_LIB_DIR` + `OPENSSL_INCLUDE_DIR`）；Linux（Debian 13）安装 `libssl-dev` 后自动走系统默认路径。若目标环境没有 OpenSSL，将 feature 换为 `bundled-sqlcipher-vendored-openssl`（需 Perl；OpenSSL 由 `openssl-src` 静态编译进产物），其余代码不变。
2. **`bundled` 构建与 `cipher_memory_security` 互斥**：只要启用 `bundled`/`bundled-sqlcipher`，libsqlite3-sys 就会传 `-DSQLITE_ENABLE_MEMORY_MANAGEMENT`（与是否 `bundled-full` 无关）。在 SQLCipher 4.14 的 bundled 构建下，开启 `PRAGMA cipher_memory_security = ON` 后，任何写操作（如 `INSERT ... RETURNING`）约有 1/3 概率栈溢出退出（SQLCipher 内存清洗路径与 SQLite 内存管理宏冲突破坏堆）。**因此本项目的 `configure()` 与参考项目一致，明确不开启 `cipher_memory_security`**，密钥保护依赖 `Zeroizing`/`zeroize`。

### 2.2 Debian 13 部署选定配置

- **选型**：`deadpool-sqlite 0.14` + `features = ["bundled-sqlcipher"]`（SQLCipher/SQLite 静态进二进制）+ **动态链接 Debian 13 的 OpenSSL 3**（`libssl-dev` 构建、运行期 `libssl3t64`）。这样 OpenSSL 安全更新随 `apt` 生效，无需为 CVE 重建 Rust 产物；SQLCipher 本体（CVE 极少）随 crate 升级重建即可。
- **不选 `bundled-sqlcipher-vendored-openssl`**：OpenSSL 静态编入后可做完全静态/scratch 镜像，但安全更新必须等上游 `openssl-src` 并发版重建，构建还需 Perl/make；仅当需要无外部依赖的单文件分发或目标环境无系统 OpenSSL 时使用。
- **不选系统 `libsqlcipher-dev` + `sqlcipher` feature**：依赖发行版 SQLCipher 版本且链接/头文件配置更绕，libsqlite3-sys 对该 feature 也提示仅 Unix 兼容；本项目用 bundled 更可控。
- **连接池规模**：显式设置 `PoolConfig::new(4)`（默认值按 CPU 数放大）。每个连接首次使用要做一次 PBKDF2-HMAC-SHA512 256k 派生，且 `cache_size=-20000` 约 20MB/连接；4 连接约 80MB。内存紧张可降到 2 或把 `cache_size` 调到 `-8000`。
- **构建方式**：在 Debian 13 原生环境或 `rust:*-trixie` 容器内构建，避免与目标 glibc 不一致。
- **密钥注入**：systemd `LoadCredential=`（`$CREDENTIALS_DIRECTORY/db_key`，文件 0600）或 `EnvironmentFile=`（0600 的 `/etc/my-server/env` 中 `MY_SERVER_DB_KEY=...`）；数据目录 `/var/lib/my-server`（0700，属服务用户）。

**兜底方案**：若目标环境既无 OpenSSL、也不便编译 vendored OpenSSL，可切换 **应用层信封加密**（不改 API / 仓储接口 / 迁移框架）：

- 主密钥（KEK）来自环境变量/文件；用 HKDF-SHA256 按 `user_id` 派生每用户数据密钥（DEK）。
- `checkins` 仅保留 `user_id/day` 定位字段，业务负载 `reps`（以及后续敏感字段）存为 `AES-256-GCM` 密文 BLOB，AAD 绑定 `user_id | day | schema_version`；`pushup_settings` 同理。
- 代价：无法用 SQL 做跨用户聚合/按 reps 过滤（本应用不需要）；需要自行管理随机 nonce 与密钥版本。主密钥轮换时重加密各用户 DEK 包装。

---

## 3. 总体架构

```
┌──────────────────────── 浏览器（web/） ────────────────────────┐
│ / 应用中心 + /pushup/ 撑住前端 + /shared/ 通用导航栏            │
│ 状态: { today, goal, records, derived }                        │
└───────────────▲───────────────────────────────┬─────────────────┘
                │ JSON + Cookie                 │ 静态资源
┌───────────────┴───────────────────────────────▼─────────────────┐
│                       axum Router                               │
│  middleware: trace → security headers → body limit → origin/csrf │
│  /api/v1/auth/*（平台统一）  /api/pushup/v1/*（撑住应用）       │
├─────────────────────────────────────────────────────────────────┤
│ api.rs      路由组装与 ApiJson 提取器                           │
│ auth/       平台账号、会话、认证 API 与规则                     │
│ apps/pushup/ 撑住应用的 api / service / domain / repository     │
│   service/    快照、打卡业务（业务规则+事务）                   │
│   domain/     纯函数：streak / best streak / totals / badges /  │
│               日期与时区（可单测，不碰 IO）                     │
│   repository/ SQL 语句（pushup_settings / pushup_checkins）     │
├─────────────────────────────────────────────────────────────────┤
│ db/         SQLCipher 连接、PRAGMA、密钥加载、迁移、备份/换钥    │
└───────────────────────────┬─────────────────────────────────────┘
                            ▼
        data/my-server.db（SQLCipher 加密）+ data/db.key（可选文件）
```

### 3.1 模块目录

```
my-server/
├── Cargo.toml                  # [[bin]] my-server
├── config-default.toml
├── sqls/                       # refinery 迁移目录（V{版本}__{名称}.sql）
│   └── V1__init.sql            # users / sessions / pushup_settings / pushup_checkins
├── src/
│   ├── main.rs                 # CLI 入口：serve / migrate / user / db
│   ├── config.rs
│   ├── state.rs                # AppState { db, config, limiter }
│   ├── error.rs                # AppError → IntoResponse
│   ├── util.rs
│   ├── db/                     # SQLCipher 连接池、密钥、迁移、备份/换钥
│   │   ├── mod.rs
│   │   ├── key.rs
│   │   └── backup.rs
│   ├── auth/                   # 平台统一账号 / 会话 / 认证 API
│   │   ├── api.rs              # /api/v1/auth/*
│   │   ├── service.rs
│   │   ├── repository.rs       # users / sessions
│   │   └── rules.rs
│   ├── apps/pushup/            # 撑住应用（与平台基础设施隔离）
│   │   ├── api.rs              # /api/pushup/v1/*
│   │   ├── domain/             # rules.rs / stats.rs（纯函数）
│   │   ├── repository.rs       # pushup_settings / pushup_checkins
│   │   └── service/            # snapshot.rs / records.rs
│   ├── api.rs                  # 路由组装、ApiJson、集成测试
│   └── middleware.rs           # 会话提取器、Origin 校验、安全头
└── web/                        # / 应用中心 + shared/ 导航栏 + pushup/ 前端
```

### 3.2 请求链路（示例：打卡）

1. 前端乐观更新 UI，`PUT /api/pushup/v1/records/2025-12-16`，body `{ "reps": 30, "expectedVersion": null }`。
2. 中间件校验会话 Cookie → `CurrentUser { id }`；校验 `Origin` / `Sec-Fetch-Site`。
3. handler 反序列化 + 校验（日期格式、非未来、reps 范围）。
4. service 在一个事务中：读取/写入 `pushup_checkins`，版本匹配则 `version+1`，否则回滚并返回 `409`。
5. 重新计算该用户 derived 摘要，返回最新 `Snapshot`。
6. 前端用响应整体替换本地状态；若请求失败，回滚到上一个快照并 Toast 提示；`409` 时直接以服务端快照为准。

---

## 4. 数据模型

SQLite 开启 `STRICT`（SQLite ≥ 3.37），时间戳为 UTC Unix 秒（`INTEGER`），日期为**用户时区下的日历日** `TEXT`（`YYYY-MM-DD`）。

```sql
-- sqls/V1__init.sql
CREATE TABLE users (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    username      TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    password_hash TEXT    NOT NULL,              -- Argon2id PHC 字符串
    timezone      TEXT    NOT NULL DEFAULT 'Asia/Shanghai',
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
) STRICT;

CREATE TABLE pushup_settings (
    user_id    INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    daily_goal INTEGER NOT NULL DEFAULT 30 CHECK (daily_goal BETWEEN 10 AND 100),
    updated_at INTEGER NOT NULL
) STRICT;

CREATE TABLE pushup_checkins (
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    day        TEXT    NOT NULL
               CHECK (day GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    reps       INTEGER NOT NULL CHECK (reps BETWEEN 5 AND 200),
    version    INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, day)
) STRICT, WITHOUT ROWID;

CREATE TABLE sessions (
    token_hash   BLOB    PRIMARY KEY,            -- SHA-256(token)，不存明文
    user_id      INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at   INTEGER NOT NULL,
    expires_at   INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_sessions_user ON sessions(user_id);
CREATE INDEX idx_sessions_expires ON sessions(expires_at);
```

设计要点：

- **多用户 schema，默认单用户使用**：所有业务表带 `user_id`，仓储层所有 SQL 必须带 `WHERE user_id = ?`；用集成测试（用户 A 不能读写用户 B 数据）保证隔离。
- **`pushup_checkins` 主键 `(user_id, day)` + `WITHOUT ROWID`**：天然幂等 upsert，按用户+日期范围扫描高效。
- **`version`**：乐观并发控制；`PUT/DELETE` 携带 `expectedVersion`（新建时为 `null`），不匹配返回 `409 Conflict` 并附当前记录，解决多设备/多标签页互相覆盖。
- **`timezone`**：登录后前端可用 `Intl.DateTimeFormat().resolvedOptions().timeZone` 上报，服务端以 `chrono-tz` 校验并存储；服务端据此计算 `today`。
- **`daily_goal` 独立表**：后续增加提醒开关、单位等设置不破坏 `users`。
- **默认关闭注册**：`security.allow_registration = false`；用 CLI `my-server user create <name>` 创建账号（首次启动可引导），避免公网暴露注册接口被滥用。
- `sessions.last_used_at` 用于滑动续期/清理过期会话（启动时 + 定时任务清理 `expires_at < now`）。

---

## 5. 数据库加密方案

### 5.1 威胁模型

| 场景 | 是否防护 |
| --- | --- |
| 服务器磁盘、备份文件、云盘快照被窃取 | ✅ SQLCipher 加密整个数据库文件及其 WAL/journal |
| 运维误传数据库文件 | ✅ 无密钥不可读 |
| 反代/网络窃听 | ✅ TLS（部署层），与应用加密独立 |
| 运行中的服务被入侵 / 内存取证 | ❌ 密钥在进程内存中，属于运行时安全范畴 |
| 元数据（DB 文件大小、存在性、访问时间） | ❌ 不隐藏 |
| 密码哈希 | ✅ Argon2id 单向；会话 token 仅存 SHA-256 |

### 5.2 SQLCipher 配置（对齐 `rust-qt-bridge/src/app.rs`）

- SQLCipher 4 默认算法：AES-256-CBC + HMAC-SHA512（先加密后 MAC），PBKDF2-HMAC-SHA512 派生。无需显式设置 `cipher_compatibility = 4`。
- **连接池**：`deadpool_sqlite::Config::new(db_path).create_pool(deadpool_sqlite::Runtime::Tokio1)`，默认惰性建连。
- **每次连接注入密钥与 PRAGMA**：在 `pool.interact(|conn| ...)`（或 `pool.get().await?.interact(...)`）闭包开头依次执行：

```rust
apply_key(conn, &key)?;   // conn.pragma_update(None, "key", password)?; 必须是该连接第一条语句
configure(conn)?;         // 连接级 PRAGMA
```

  - `apply_key` 通过 `pragma_update(None, "key", password)` 注入口令式密钥（参考项目做法）；对已成功派生密钥的连接重复调用是幂等 no-op。
  - 关闭池或空闲回收后新建的连接必须重新走 `apply_key`，因此封装在 `Db::interact()` 统一处理，禁止绕过封装直接使用 `Pool`。
- **连接级 PRAGMA（沿用参考项目的取值与理由）**：

```sql
PRAGMA journal_mode = WAL;          -- 读写不互斥；WAL 同样被 SQLCipher 加密
PRAGMA synchronous = NORMAL;        -- 仅 checkpoint 时 fsync，降低提交延迟
PRAGMA busy_timeout = 5000;         -- 等锁 5s 而非立即 SQLITE_BUSY
PRAGMA foreign_keys = ON;           -- 外键约束
PRAGMA temp_store = MEMORY;         -- 临时表/排序放内存
PRAGMA cache_size = -20000;         -- 页缓存约 20MB
PRAGMA wal_autocheckpoint = 1000;   -- 默认值，显式写出
```

  - **不设置** `cipher_memory_security = ON`（原因见 §2.1 与 `bundled-full` 的冲突）。
  - `foreign_keys` 必须在事务外设置；`configure()` 在每次 `interact` 中执行是安全的（`journal_mode` 等为幂等设置）。
- **密钥错误识别**：在迁移前先执行探针 `SELECT count(*) FROM sqlite_master;`（参考项目用 `sqlite_master`），使密钥错误以未包装的 `rusqlite::Error::SqliteFailure(_, _)`（`ErrorCode::NotADatabase`）出现在错误链中；通过 `e.chain().any(|c| matches!(c.downcast_ref::<rusqlite::Error>(), Some(rusqlite::Error::SqliteFailure(f, _)) if f.code == ErrorCode::NotADatabase))` 识别，并映射为「密钥错误或数据库损坏」。**绝不**在打开失败时自动重建/覆盖数据库。
- **备份/恢复/换钥前的完整性检查**：仍可使用 `PRAGMA cipher_integrity_check` / `PRAGMA integrity_check`（参考项目未实现，属于本项目的备份命令增强）。
- 数据库文件、WAL、SHM 均由 SQLCipher 按页加密；`temp_store = MEMORY` 避免临时文件落盘。

### 5.3 密钥管理

- **密钥形态**：与参考项目一致，使用**口令字符串**（`PRAGMA key = '<secret>'`，由 SQLCipher 内部 PBKDF2-HMAC-SHA512 派生；每次新建连接派生一次，凭据缓存于该连接）。为保持高熵，自动生成的密钥为 32 字节 `OsRng` 随机数的 base64url（43 字符）；也允许部署者从环境变量注入任意强口令。
- **来源优先级**：环境变量 `MY_SERVER_DB_KEY` > `database.key_file` 指定文件 > 首次启动自动生成并写回文件。
- **自动生成**：写入 `data/db.key`：
  - Unix：以 `0o600` 创建（`OpenOptionsExt::mode`），启动时检查权限过宽则警告/拒绝启动。
  - Windows：放在用户数据目录，依赖目录 ACL；文档说明可用环境变量/Docker secrets 替代。
- **不入库**：`data/`、`*.key`、`.env` 加入 `.gitignore`；`config.toml` 禁止出现密钥。
- **内存保护**：沿用参考项目的模式——密钥用 `Zeroizing<String>` 持有，成功时所有权移入 `AppState`/`Db`，失败或 Drop 时自动清零（不需要也不应依赖显式 `zeroize()`）；禁止实现/派生 `Debug` 输出密钥，日志与错误信息脱敏。Web 服务在启动时解锁数据库（相当于参考项目 `unlock()` 的一次性执行），不做运行期上锁/解锁。
- **后续扩展**：如需在数据库被拖走后仍保护 `reps` 明细，可在仓储层前加 §2.1 的应用层字段加密；当前以 SQLCipher 为唯一落盘加密边界。

### 5.4 备份与密钥轮换

- **热备份（推荐）**：`my-server db backup <dst>` 通过 `ATTACH DATABASE '<dst>' AS backup KEY '<备份口令>'` + `SELECT sqlcipher_export('backup')` + `DETACH`，可导出为**另一把备份口令**加密的副本，并执行 `PRAGMA integrity_check`。备份密钥独立于主密钥，便于离线保存。
- **简单冷备份**：停服后复制 `my-server.db`（含已 checkpoint 的 WAL）与密钥文件；文档强调备份密钥与数据分离存放。
- **轮换**：`my-server db rekey` 读取新密钥 `MY_SERVER_DB_KEY_NEW`，单连接独占模式下执行 `PRAGMA wal_checkpoint(TRUNCATE)` → `conn.pragma_update(None, "rekey", new_key)` → 校验 → 原子替换密钥文件。运行中的服务需先停止（CLI 检测锁或文档约定）。
- **恢复演练**：集成测试覆盖「加密备份 → 用备份密钥恢复 → 数据完整」。

---

## 6. 数据库迁移方案（对齐 `rust-qt-bridge`：refinery）

- **工具与目录**：`refinery = { version = "0.10", features = ["rusqlite"] }`，迁移文件放在 `sqls/`，命名为 `V{版本}__{名称}.sql`（当前项目从 `sqls/V1__init.sql` 开始，应用私有表统一带 `<app>_` 前缀），编译期嵌入：

```rust
mod embedded {
    use refinery::embed_migrations;
    embed_migrations!("./sqls");
}
```

  本项目首个迁移改为 `sqls/V1__init.sql`，编号严格递增、只前进（forward-only）。
- **版本记录**：refinery 在库内维护 `refinery_schema_history` 表（version / name / applied_on / checksum），启动时读取已应用迁移与本二进制内嵌迁移比对：
  - 已应用但本地缺失（旧程序打开新库）或校验和不一致时，refinery 报错并**拒绝启动**，防止破坏数据；
  - 已应用的迁移不会重复执行（no-op）。
- **执行方式**：在持有连接池的一个连接上完成 `apply_key` → 探针查询 → `configure` → `embedded::migrations::runner().run(conn)`（与参考项目 `migrate_pool` 相同）。refinery 的 rusqlite 驱动对每个迁移/查询都使用 `conn.transaction()` 并在事务中执行，失败自动回滚。
- **执行规则**：
  1. 启动时自动检查并迁移（`my-server migrate` 可显式执行同一流程）。
  2. 若检测到待应用迁移且数据库非空：先做一致性检查并生成 `data/backups/pre-migrate-v{old}-{ts}.db` 加密副本（`sqlcipher_export`），备份失败则中止（参考项目没有此步，是本项目的增强）。
  3. 迁移 SQL 内不依赖应用层代码，也不包含 `PRAGMA key`/`rekey` 等连接级特殊语句。
  4. `PRAGMA foreign_keys` 在事务外；如迁移需重建表，采用 SQLite 推荐流程（建新表 → 拷数据 → 删旧表 → 改名），提交后执行 `PRAGMA foreign_key_check`。
- **兼容策略**：优先「扩展-回填-切换」；破坏性变更（删列/改语义）分多个版本发布，至少保留一个版本的兼容窗口。
- **测试**：CI 中对迁移做「空库 → 最新」「已到 V1 → 最新并保留数据」「重复执行 no-op」「移除已应用迁移版本/篡改校验和时拒绝启动」测试；对旧版 schema 构造样例数据验证升级后数据可读。
- **与 SQLCipher 的关系**：迁移前必须先完成 `apply_key` 与探针查询，保证错误密钥不会被 refinery 包装成难识别的错误；`refinery_schema_history` 位于加密页内。

---

## 7. 领域逻辑（stats）

Rust 端复刻并接管现有 JS 派生逻辑，作为唯一权威实现（前端改读接口结果）：

- `current_streak(records, today)`：今天已打卡从今天起算，否则从昨天起算；向前连续计数（与 `calcCurrentStreak` 一致）。
- `best_streak(records)`：按日期排序，相邻日 `+1 天` 连续则累加，否则重置为 1。
- `totals(records)`：`days`、`total_reps`、`max_reps`、`avg = round(total / days)`。
- `week(today)`：周一起始的 7 天状态。
- `month_stats(records, year, month, today)`：`done_days`、`reps`、`elapsed`（当月为今天日期，过去月为总天数，未来月 0/拒查）、`rate = round(done / max(1, elapsed) * 100)`。
- `next_milestone(streak, best)`：`MILESTONES = [3,7,14,21,30,60,100,200,365]`。
- `badges(derived)`：6 枚徽章的 `unlocked / progress / progressText` 文案与现有前端一致。
- **时钟注入**：领域函数接收 `today: NaiveDate` 参数，不在内部读系统时间，便于单测和跨时区验证。
- 数据量评估：个人 10 年记录 ≤ 3650 行，加载全量历史在内存中计算为亚毫秒级；无需 SQL 聚合或缓存。前端历史月统计也由服务端 `stats` 或在已获取的 `records` 上计算（见 §8）。

---

## 8. API 设计

平台认证统一前缀 `/api/v1/auth`，应用接口统一前缀 `/api/<app>/v1`（当前为 `/api/pushup/v1`）；JSON，`Content-Type: application/json; charset=utf-8`。认证靠 Cookie，不使用 `Authorization` 头；前端同源部署，无需 CORS。

### 8.1 认证

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| `POST` | `/api/v1/auth/login` | `{ "username": "...", "password": "..." }`，成功 `204` + `Set-Cookie: my-server_session=...; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=2592000` |
| `POST` | `/api/v1/auth/logout` | 删除当前会话并清 Cookie（幂等） |
| `GET` | `/api/v1/auth/me` | 返回当前用户 `{ id, username, timezone }`；未登录 `401` |
| `PATCH` | `/api/v1/auth/me` | 更新 `timezone`（可选） |

- 登录失败统一 `401 {"code":"invalid_credentials"}`，不区分用户不存在/密码错误；不存在用户时执行一次伪哈希校验以对齐耗时。
- 登录限速：内存滑动窗口，按 `username` 与来源 IP 双维度（如 5 次/5 分钟，超限 `429` 带 `Retry-After`）；会话 token 32 字节随机（`OsRng`），Cookie 值 base64url，DB 存 `SHA-256(token)`。
- 会话绝对过期 30 天（可配置），每次使用滑动延长 `last_used_at` 并可选刷新 Cookie；密码修改/退出登录清除该用户全部或当前会话。
- 修改他人不可见的资源统一返回 `404`（避免探测）。

### 8.2 数据读写

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| `GET` | `/api/pushup/v1/snapshot` | 初始/刷新全量快照（见 8.3） |
| `PUT` | `/api/pushup/v1/records/{day}` | 创建或修改某天打卡：`{ "reps": 30, "expectedVersion": null \| 3 }`；返回最新 `Snapshot` |
| `DELETE` | `/api/pushup/v1/records/{day}?expectedVersion=3` | 删除某天打卡（`expectedVersion` 可省略则强制覆盖）；返回最新 `Snapshot` |
| `PATCH` | `/api/pushup/v1/settings` | `{ "dailyGoal": 40 }`；返回最新 `Snapshot` |
| `GET` | `/api/pushup/v1/stats?month=YYYY-MM` | 任意月份汇总（历史页切月用，可选） |
| `GET` | `/api/pushup/v1/export` | 导出明文 JSON（`goal + records`），便于用户迁移/备份；不缓存 |

- 日期校验：必须为合法 `YYYY-MM-DD`，且 `day <= today`（用户时区）；未来日期 `422`。
- 数值校验：`reps ∈ [5, 200]`、`dailyGoal ∈ [10, 100]`；`422` 返回字段级错误。
- 幂等性：`PUT` 相同 reps 重复提交结果一致（版本是否 +1 可定为「值未变化则不写、直接返回当前快照」）；`DELETE` 不存在时返回当前快照（成功语义），便于撤销重放。
- `409 Conflict` 返回 `{ "code": "version_conflict", "current": { ... } | null }`，前端直接用 `current` 或重新拉取快照。
- 所有变更接口返回完整 `Snapshot`，避免前端多次往返与本地状态不一致；配合 `examples` 快照压缩后 < 30KB。

### 8.3 Snapshot 结构

```json
{
  "today": "2025-12-16",
  "user": { "id": 1, "username": "me", "timezone": "Asia/Shanghai" },
  "settings": { "dailyGoal": 30 },
  "records": {
    "2025-12-15": { "reps": 30, "version": 2, "updatedAt": 1765795200 }
  },
  "derived": {
    "currentStreak": 4,
    "bestStreak": 13,
    "totals": { "days": 48, "totalReps": 1470, "maxReps": 45, "avg": 31 },
    "today": { "done": false, "reps": 0, "version": null },
    "week": [
      { "day": "2025-12-15", "done": true, "isToday": false, "isFuture": false }
    ],
    "month": { "year": 2025, "month": 12, "doneDays": 10, "reps": 310, "elapsed": 16, "totalDays": 31, "rate": 63 },
    "nextMilestone": { "next": 7, "progress": 0.571 },
    "badges": [ { "id": "first", "unlocked": true, "progress": 1, "progressText": "累计打卡 48 天" } ]
  }
}
```

- 时间线以服务端 `today` 为准（用户时区），避免手机时区与服务端不一致导致「未来日期」或连续天数错位；天气问候等纯展示可继续用本地小时。
- 历史页切换月份：前端可视需要调用 `/stats?month=YYYY-MM`，或基于已持有的全量 `records` 复算月汇总（月汇总本身只是展示聚合，不涉及连续天数规则）。**连续天数/徽章/总额只信服务端**。

### 8.4 错误格式（RFC 7807 风格）

```json
{ "type": "about:blank", "title": "validation_error", "status": 422,
  "detail": "reps must be between 5 and 200", "code": "invalid_reps", "errors": { "reps": "5..=200" } }
```

常见状态码：`400`（JSON 语法/格式）、`401`（未登录/会话过期）、`403`（Origin 校验失败）、`404`、`405`、`409`（版本冲突）、`413`（body 超限）、`422`（语义校验）、`429`（限速）、`500`（内部错误，仅返回通用信息并记录 trace id）。

---

## 9. 认证与安全细节

- **Cookie**：`HttpOnly`、`SameSite=Lax`、`Path=/`、生产 `Secure`（配置 `security.cookie_secure`，本地 http 开发可关）、`Max-Age` 与会话一致；Cookie 名加前缀 `__Host-`（当 Secure 且同源时）可选。
- **CSRF**：SameSite=Lax + 对所有非 GET 请求校验 `Origin`（缺失时回退 `Sec-Fetch-Site: same-origin`），不匹配返回 `403`；同源部署下不需要额外 CSRF token（若未来跨域部署则启用双提交 token）。
- **会话固定**：登录成功后生成全新 token，删除旧会话记录。
- **Argon2id**：`m=19456, t=2, p=1`，`SaltString::generate(&mut OsRng)`；参数写入 hash 字符串，未来升级参数不影响旧密码校验。
- **安全响应头**：`Content-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`（现有页面无内联脚本/样式，可直接满足）；`X-Content-Type-Options: nosniff`、`Referrer-Policy: no-referrer`、`X-Frame-Options: DENY`、`Permissions-Policy` 收紧。HTTPS 部署时加 `Strict-Transport-Security`。
- **请求限制**：JSON body 上限 16 KiB，请求超时（tower `Timeout`），静态文件 CORS 不开放。
- **日志**：`tracing` 记录方法、路径（不含 query 中的敏感值）、状态码、耗时、user_id、trace_id；**禁止**记录密码、Cookie、密钥、请求体中的 reps。
- **前端 XSS**：现有渲染使用模板字符串 `innerHTML`，但数据均为严格校验后的日期/数字；移除演示种子后仍保持不渲染服务端任意字符串（用户名展示用 `textContent` 或转义）。
- **账号创建**：默认关闭自助注册；`my-server user create` 本地交互输入密码（`rpassword`），或由部署者通过环境变量一次性初始化。
- **删除数据**：`secure_delete = ON`；提供 `DELETE /api/v1/auth/me`（P2，二次确认）级联删除用户全部数据。

---

## 10. 前端改造方案（web/）

保留现有 `index.html` / `styles.css` / `app.js` 的结构、视觉与动效，做最小侵入式改造：

1. **新增 `web/pushup/api.js`**：`request(method, path, body)` 封装 fetch（`credentials: 'same-origin'`、JSON、错误解析、`401` 统一跳登录）；导出 `api.login/logout/snapshot/putRecord/deleteRecord/updateSettings`。
2. **启动流程**：`GET /api/v1/auth/me` → 未登录渲染登录页（复用现有设计系统的卡片/按钮/Toast，不新增框架）；已登录 `GET /api/pushup/v1/snapshot` 填充状态。删除 `seedRecords()`（README 同步更新演示数据说明）。
3. **状态对齐**：`state.records / state.goal / state.today / state.derived` 全部来自快照；`getDerived()` 改为返回服务端 `derived`；`TODAY_KEY` 使用快照 `today`。历史月统计调用 `/stats` 或本地对 `records` 聚合。
4. **写操作**：
   - 打卡/撤销/补记/目标修改继续先本地乐观渲染（保留动效连贯性，前端保留同一套纯函数用于即时派生展示），随后调用 API；成功后以响应 `Snapshot` 覆盖状态；失败回滚到操作前快照并 Toast 提示；`409` 重新拉取服务端快照。
   - 写请求经 `api.js` 内 Promise 队列串行化，保证连续点击/撤销的顺序与服务端 `version` 一致；必要时禁用重复提交按钮。
   - 撤销 = 用保存的前一条记录版本重放 `PUT`（旧值）或 `DELETE`；操作前记录 `previousRecord`。
5. **加载/错误状态**：首屏加载骨架屏；网络错误显示可重试提示；`401` 时清空状态回登录页。
6. **新增 UI**：登录页（用户名/密码、错误提示、加载中）、顶部栏用户入口与退出登录（沿用现有胶囊/弹层样式）；可选：设置时区/导出数据入口。
7. **可访问性/响应式**：沿用现有 aria、焦点陷阱、`inert`、`prefers-reduced-motion`；登录表单补齐 label 与错误 `aria-describedby`。
8. **缓存策略**：HTML 与 `app.js`/`api.js`/`styles.css` 使用 `Cache-Control: no-cache` + ETag（无构建哈希，避免旧缓存）；favicon 可长缓存。

---

## 11. 配置与部署

### 11.1 配置示例（`config-default.toml`，密钥不进此文件）

```toml
[server]
bind = "127.0.0.1:8080"
static_dir = "web"
request_timeout_secs = 15
body_limit_bytes = 16384

[database]
path = "data/my-server.db"
# key_env = "MY_SERVER_DB_KEY"         # 默认
# key_file = "data/db.key"           # 可选；不存在且无环境变量时自动生成
backup_dir = "data/backups"
auto_backup_before_migrate = true

[security]
cookie_secure = true                 # 本地 http 开发设为 false
session_ttl_days = 30
allow_registration = false
login_rate_limit = { max_attempts = 5, window_secs = 300 }

[app]
default_timezone = "Asia/Shanghai"
```

- 环境变量覆盖：`MY_SERVER_CONFIG`、`MY_SERVER_BIND`、`MY_SERVER_STATIC_DIR`、`MY_SERVER_DB_PATH`、`MY_SERVER_DB_KEY`、`MY_SERVER_KEY_FILE`、`MY_SERVER_BACKUP_DIR`、`MY_SERVER_POOL_SIZE`、`MY_SERVER_COOKIE_SECURE`、`MY_SERVER_DEFAULT_TIMEZONE`；密钥仅用 `MY_SERVER_DB_KEY` / 文件。（`config-default.toml` 中 `allow_registration` 当前仅保留配置项，注册默认通过 CLI 建号。）
- CLI（clap）：
  - `my-server serve`（默认）
  - `my-server user create <username>` / `user passwd <username>`
  - `my-server migrate`
  - `my-server db backup <out>`
  - `my-server db rekey`
  - `my-server db check`
- 部署形态：单二进制 + `web/` 目录 + `data/` 持久卷；systemd 单元限制工作目录与权限；容器镜像以 `debian:13-slim`（运行期装 `libssl3t64`、`ca-certificates`、`tzdata`）非 root 运行；**TLS 交给 Caddy/Nginx 反代**（或 `axum-server` rustls 作为可选特性），不在应用内管理证书。Debian 13 构建需 `build-essential pkg-config libssl-dev`。
- 健康检查：`GET /healthz`（仅返回 `ok` 与版本，不暴露 DB 细节）。
- 优雅停机：`tokio::signal` 捕获 SIGINT/SIGTERM，停止接收新连接并等待在途请求，最后 WAL checkpoint 并关闭连接。

---

## 12. 测试策略

| 层级 | 内容 |
| --- | --- |
| 领域单测 | 迁移现有 JS 逻辑的边界用例：今天已/未打卡的 current streak、间隔与跨月/跨年/闰年、空记录、`avg` 取整、月出勤率、徽章阈值、里程碑；用 JS 种子数据构造固定 fixture 对比期望值 |
| 规则校验 | reps/goal 边界、非法日期 `2025-02-30`、未来日期（用户时区跨日边界） |
| 加密测试 | 关闭连接后用错误密钥打开失败且错误码为 `NotADatabase`（映射为友好提示）；对 DB 文件原始字节断言不含明文 `reps`/用户名；`db rekey` 后旧密钥打不开、新密钥可读；`db backup` 导出文件可用备份密钥恢复 |
| 迁移测试 | 空库到最新；V1→V2 保留数据；重复迁移 no-op；库中存在本二进制未内嵌的迁移版本或校验和不一致时拒绝启动；迁移前备份生成 |
| 仓储/服务 | 用户隔离（A 不能读写 B）；版本冲突 409；并发 PUT 同一天只有一个成功；会话过期/吊销 |
| API 集成 | `tower::ServiceExt::oneshot` + tempdir 配置：登录→snapshot→打卡→撤销→改目标→历史补记全流程；未登录 401、跨源 POST 403、限速 429、错误格式 |
| 前端 | 手动验收清单（现有动效/键盘/读屏）；可选 Playwright E2E（无构建依赖，作为开发依赖） |
| CI | `cargo fmt --check`、`cargo clippy -D warnings`、`cargo test`（Linux + Windows 至少编译）、前端静态检查（可选） |

---

## 13. 实施里程碑

| 里程碑 | 内容 | 完成标准 |
| --- | --- | --- |
| M0 设计 | 本文档；确认选型与取舍 | 设计评审通过 |
| M1 骨架与存储 | Cargo 工程（deadpool-sqlite 0.14 + refinery 0.10 + zeroize）、配置、日志、CLI、`/healthz`、SQLCipher 连接池 `apply_key`/`configure` 封装、密钥加载、`sqls/V1__init.sql`、领域 stats + 单测 | 本地 Windows 构建通过（含 OpenSSL 链接验证）；加密与迁移测试绿；静态托管可用 |
| M2 认证 | 用户创建 CLI、Argon2id、登录/登出/会话中间件、限速、Origin 校验、安全头 | 集成测试覆盖认证全流程 |
| M3 业务 API | snapshot / records PUT·DELETE / settings PATCH / stats / export；乐观并发；用户隔离 | API 测试绿；与前端契约一致 |
| M4 前端接入 | `api.js`、登录页、快照状态、乐观更新与回滚、撤销重放、移除种子数据、README 更新 | 浏览器手测：打卡/撤销/补记/切月/徽章/断网回滚全部正常 |
| M5 加固与交付 | 备份/恢复/换钥 CLI 与测试、优雅停机、Dockerfile、systemd 示例、部署/运维文档、E2E 冒烟 | 一键启动 + 备份恢复演练通过 |

---

## 14. 默认决策与待确认项

已按以下默认值设计，如无异议将按此实施：

1. **多用户 schema、默认关闭注册**，通过 CLI 创建账号；单用户部署也走登录。
2. **数据库选型与加密配置对齐 `F:\workspace\CxPlay\MyApp\rust-qt-bridge`，并按 Debian 13 部署选定**：`deadpool-sqlite 0.14`（`bundled-sqlcipher`）+ `refinery 0.10`（`sqls/V{n}__*.sql`）+ `zeroize`；动态链接 Debian 系统 OpenSSL 3；口令式密钥、每次 `interact` 注入 `apply_key`/`configure`、探针查询识别错误密钥、不开启 `cipher_memory_security`；连接池显式限制为 4。若目标环境缺少 OpenSSL 则切换 `bundled-sqlcipher-vendored-openssl`；仍不可行才启用 §2.1 应用层信封加密兜底（API/仓储不变）。
3. **Cookie 服务端会话**，不是 JWT；会话 30 天。
4. **服务端权威计算连续天数/徽章/累计**，前端只做展示聚合；`today` 以用户时区为准。
5. **前端保持原生无构建**；不引入框架/打包器。
6. **部署默认 `127.0.0.1:8080` + 反代 TLS**；应用不直接处理证书。

待确认（如无回复按默认执行）：

- 是否需要公开注册/邀请码，还是仅 CLI 建号？（默认 CLI 建号）
- 是否需要保留「演示模式」（无后端时展示种子数据）？（默认移除，数据全部真实持久化）
- 是否需要数据导出为 CSV/JSON 的界面入口？（默认提供 JSON 导出 API，界面入口 P2）
