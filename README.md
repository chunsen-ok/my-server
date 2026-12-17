# my-server

个人多应用后端与统一入口。一个 Rust 单二进制进程同时承担：

- **应用中心**：`/` 提供门户首页与通用导航栏，统一进入各个应用；
- **共享底座**：统一账号/会话（Argon2id + HttpOnly Cookie）、SQLCipher 全库加密的 SQLite、refinery 版本化迁移、备份/换钥；
- **独立应用**：每个应用拥有自己的路由前缀、数据表前缀与静态前端目录，按需接入。

当前已接入的应用：

| 应用 | 入口 | 接口前缀 | 说明 |
| --- | --- | --- | --- |
| 撑住（Pushup） | `/pushup/` | `/api/pushup/v1` | 每日俯卧撑打卡：今日打卡、月历补记、连续天数与徽章 |

## 快速开始（开发）

环境要求：Rust 1.95+（edition 2024）、OpenSSL 开发库（Windows 需设置 `OPENSSL_DIR` 或 `OPENSSL_LIB_DIR` + `OPENSSL_INCLUDE_DIR`；Debian/Ubuntu 安装 `libssl-dev`）。

```bash
# 1. 本地开发配置（http://localhost 登录需将 cookie_secure 设为 false）
cp config-default.toml config.toml
# 编辑 config.toml：[security] cookie_secure = false

# 2. 创建平台用户（所有应用共用；密码至少 8 位）
#    也可用 MY_SERVER_PASSWORD 环境变量非交互传入
cargo run -- user create alice --timezone Asia/Shanghai

# 3. 启动服务（首次启动若未提供 MY_SERVER_DB_KEY，会自动生成 data/db.key）
cargo run -- serve
# 应用中心：http://127.0.0.1:8080/
# 撑住：    http://127.0.0.1:8080/pushup/

# 测试（领域单测、加密/迁移测试、API 集成测试）
cargo test
```

> Windows 本地若没有系统 OpenSSL，可将 `Cargo.toml` 中 `deadpool-sqlite` 的 feature 改为
> `bundled-sqlcipher-vendored-openssl`（需要 Perl + MSVC 工具链），或设置 `OPENSSL_DIR`
> （本机 `.cargo/config.toml` 已验证 `E:/Qt/Tools/OpenSSLv3/Win_x64`），并把其 `bin` 目录加入 `PATH` 以便运行时找到 `libcrypto-3-x64.dll`。

## 目录结构

```
├── Cargo.toml
├── config-default.toml              # 默认配置示例
├── sqls/
│   └── V1__init.sql                 # 平台用户/会话表 + pushup 私有表（pushup_ 前缀）
├── src/
│   ├── main.rs                      # CLI 入口（serve / migrate / user / db）
│   ├── api.rs                       # 平台路由组装、ApiJson、集成测试
│   ├── config.rs                    # 配置加载与环境变量覆盖
│   ├── state.rs                     # 共享状态与登录限速
│   ├── error.rs                     # 统一 problem+json 错误
│   ├── middleware.rs                # 会话提取器、Origin 校验、安全头
│   ├── util.rs
│   ├── db/                          # SQLCipher 连接池、密钥、迁移、备份/换钥
│   ├── auth/                        # 平台统一认证：service / repository / rules / api
│   │   └── api.rs                   # /api/v1/auth/*
│   └── apps/
│       ├── mod.rs
│       └── pushup/                  # 撑住应用（与平台基础设施隔离）
│           ├── api.rs               # /api/pushup/v1/*
│           ├── domain/              # 规则校验、streak / 徽章 / 月统计（纯函数）
│           ├── repository.rs        # pushup_* 表 SQL；所有查询按 user_id 隔离
│           └── service/             # 快照、打卡业务
├── web/
│   ├── index.html                   # 应用中心首页
│   ├── portal.css / portal.js / favicon.svg
│   ├── shared/                      # 通用导航栏与应用目录（apps.js / nav.js / nav.css）
│   └── pushup/                      # 撑住前端（index.html / api.js / app.js / styles.css）
├── docs/
│   ├── pushup-design.md             # 撑住应用设计与技术选型
│   └── deploy-debian-tailscale.md   # Debian 13 + Tailscale 部署
├── deploy/                          # systemd 单元、生产配置与环境变量示例
└── Dockerfile
```

## 通用导航栏与应用中心

- 门户首页 `/` 与每个应用页面顶部共用 `web/shared/nav.js` + `nav.css` 渲染的导航栏。
- 应用清单独集中在 `web/shared/apps.js`（`window.MyServerApps`），导航栏与门户卡片读取同一份列表；新增应用只需追加一项。
- 页面只需放置挂载点 `<div id="app-nav"></div>`，并引入共享样式/脚本。

### 接入新应用约定

1. 后端在 `src/apps/<app>/` 下实现 `api.rs` / `domain/` / `repository.rs` / `service/`，接口统一挂在 `/api/<app>/v1/...`；
2. 私有数据表在迁移中使用 `<app>_` 前缀，并通过 `user_id` 与平台用户关联；
3. 在 `src/apps/mod.rs` 声明模块，在 `src/api.rs::build_router` 中 `.merge(apps::<app>::api::router())`；
4. 前端放在 `web/<app>/`，页面引用 `/shared/nav.css`、`/shared/apps.js`、`/shared/nav.js` 并添加 `<div id="app-nav"></div>`；
5. 在 `web/shared/apps.js` 中追加应用条目，导航栏与门户首页自动出现入口；
6. 新增 `sqls/V{n}__<name>.sql` 迁移，不要修改已发布的迁移文件。

## 配置

默认读取当前目录 `config.toml`（可由 `MY_SERVER_CONFIG` 指定路径），不存在时使用内置默认值。示例见 `config-default.toml`，生产环境示例见 `deploy/config.toml`。

| 配置项 | 默认值 | 说明 |
| --- | --- | --- |
| `server.bind` | `127.0.0.1:8080` | 监听地址 |
| `server.static_dir` | `web` | 前端静态资源目录（含应用中心与各应用） |
| `database.path` | `data/my-server.db` | SQLCipher 加密数据库文件（多应用共享同一库） |
| `database.key_file` | `data/db.key` | 密钥文件（`MY_SERVER_DB_KEY` 优先；文件权限需 0600，首次启动自动生成） |
| `database.pool_size` | `4` | 连接池大小（每个连接约 20MB 页缓存） |
| `database.auto_backup_before_migrate` | `true` | 检测到待应用迁移时先导出加密备份到 `backup_dir` |
| `security.cookie_secure` | `true` | HTTPS 部署保持 true；本地 http 开发设 false |
| `security.session_ttl_days` | `30` | 会话有效期 |
| `security.login_max_attempts` | `5` | 登录失败限速（窗口 `login_window_secs`，默认 300s） |
| `app.default_timezone` | `Asia/Shanghai` | 创建用户时的默认时区 |

常用环境变量覆盖：`MY_SERVER_CONFIG`、`MY_SERVER_BIND`、`MY_SERVER_STATIC_DIR`、`MY_SERVER_DB_PATH`、`MY_SERVER_DB_KEY`、`MY_SERVER_KEY_FILE`、`MY_SERVER_BACKUP_DIR`、`MY_SERVER_POOL_SIZE`、`MY_SERVER_COOKIE_SECURE`、`MY_SERVER_DEFAULT_TIMEZONE`。

> 从旧版 `pushup` 升级：默认数据库文件由 `data/pushup.db` 改为 `data/my-server.db`，可在停服后将旧库文件重命名为 `data/my-server.db`（新库直接使用 `pushup_settings` / `pushup_checkins` 表名）。

## 命令行

```bash
my-server serve                 # 启动服务（默认子命令）
my-server migrate               # 打开数据库并执行迁移
my-server user create <name>    # 创建平台用户（交互输入密码）
my-server user passwd <name>    # 修改密码并吊销该用户所有会话
my-server db check              # 完整性检查
my-server db backup <out.db>    # 用 MY_SERVER_BACKUP_KEY 导出并校验加密备份
my-server db rekey              # 用 MY_SERVER_DB_KEY_NEW 轮换密钥（需先停服）
```

## 数据库加密与迁移

- **加密**：`deadpool-sqlite 0.14`（`bundled-sqlcipher`）+ 系统 OpenSSL。SQLCipher 4 默认 AES-256-CBC + HMAC-SHA512；密钥用 `PRAGMA key` 注入，`Zeroizing<String>` 持有并自动清零。
- **连接配置**：每次 `interact` 先 `apply_key` 再 `configure`（WAL、NORMAL、busy_timeout=5s、foreign_keys=ON、temp_store=MEMORY、cache_size=-20000）。**不开启** `cipher_memory_security`（与 bundled 的 `SQLITE_ENABLE_MEMORY_MANAGEMENT` 冲突）。
- **错误密钥**：探针查询 `SELECT count(*) FROM sqlite_master`，通过 `ErrorCode::NotADatabase` 识别并提示「数据库密钥错误，或数据库文件已损坏」；绝不自动重建数据库。
- **迁移**：`refinery 0.10`，`sqls/V{n}__{name}.sql` 编译期嵌入（当前从 `V1__init.sql` 开始），版本与校验和记录在 `refinery_schema_history` 表；待应用迁移前先自动导出加密备份，再事务化执行。
- **备份/换钥**：`MY_SERVER_BACKUP_KEY='...' my-server db backup backup.db` 导出独立密钥加密副本并校验；`MY_SERVER_DB_KEY_NEW='...' my-server db rekey` 轮换主密钥。

## 部署

- Debian 13 + systemd + Tailscale Serve 完整步骤见 [`docs/deploy-debian-tailscale.md`](docs/deploy-debian-tailscale.md)。
- systemd 单元：`deploy/my-server.service`；生产配置：`deploy/config.toml`；密钥环境变量示例：`deploy/my-server.env.example`。
- 容器部署：`docker build -t my-server .`，挂载 `/var/lib/my-server`，通过 `MY_SERVER_DB_KEY` 注入密钥。
- 定时备份示例（cron）：
  `MY_SERVER_BACKUP_KEY=... MY_SERVER_CONFIG=/etc/my-server/config.toml /opt/my-server/my-server db backup /backup/my-server-$(date +%F).db`，备份密钥与数据库分开存放。

## API 摘要

平台认证（所有应用共用）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| `POST` | `/api/v1/auth/login` | 登录，成功后设置 HttpOnly `my-server_session` Cookie |
| `POST` | `/api/v1/auth/logout` | 注销当前会话 |
| `GET` · `PATCH` | `/api/v1/auth/me` | 当前用户 / 更新时区 |
| `GET` | `/healthz` | 健康检查 |

撑住应用（`/api/pushup/v1`）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| `GET` | `/snapshot` | 全量快照：`today / user / settings / records / derived` |
| `PUT` | `/records/{YYYY-MM-DD}` | `{ "reps": 30, "expectedVersion": null \| n }`，返回最新快照；版本不匹配 409 |
| `DELETE` | `/records/{YYYY-MM-DD}?expectedVersion=n` | 删除打卡，返回最新快照 |
| `PATCH` | `/settings` | `{ "dailyGoal": 40 }`，返回最新快照 |
| `GET` | `/stats?month=YYYY-MM` | 任意月份汇总 |
| `GET` | `/export` | 导出 JSON 数据 |

错误统一为 problem+json（`status / code / detail / errors / current`）；所有非 GET 请求校验 `Origin` / `Sec-Fetch-Site`；响应带 CSP、`nosniff`、`X-Frame-Options: DENY` 等安全头。应用详细设计见 [`docs/pushup-design.md`](docs/pushup-design.md)。
