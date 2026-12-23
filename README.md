# 🚀 Web Terminal v2 — Rust SSH Workbench

一个基于 **Rust + React** 全栈重构的现代 Web SSH 运维工作台，提供类 Termius / Tabby 的多标签终端体验、SFTP 网页文件管理、AES-256-GCM 加密 SQLite 凭据库与快捷命令片段，最终打包为**单一可执行文件**。

## ✨ 核心特性

- 🖥️ **多标签页 SSH 终端（会话持久）**：支持同时打开多个互不干扰的实时 SSH 会话标签；会话由服务端常驻，刷新页面或退出重新登录后自动恢复标签、重连 SSH 并回放历史输出，只有关闭标签或空闲超时才销毁；支持终端尺寸自适应 (`resize`)、重连/断开与字号实时调整。
- 🔐 **SSH 私钥认证 + AES-256-GCM 加密库**：支持密码和 OpenSSH/PEM 私钥（含可选口令）登录，所有凭据在写入 SQLite (`data/web_terminal.db`) 前均经 AES-256-GCM 加密；凭据永不下发前端。自动兼容并迁移旧版 `hosts.json`。
- 📂 **SFTP 网页文件管理器**：内置侧滑 SFTP 面板，支持远端目录浏览、路径跳转、文件下载、新建目录、重命名与删除；上传支持多选、拖拽、文件夹上传与并发队列（进度、速度、取消、重试、同名冲突处理），后端流式分块写入不占内存。
- 📝 **在线文件编辑**：SFTP 内双击或点击编辑图标即可在标签页中打开 CodeMirror 6 编辑器，支持常见语言语法高亮、搜索替换、UTF-8/GBK 编码识别、原子写入与远端修改冲突检测。
- 📊 **主机监控面板**：右侧任务管理器风格抽屉，实时展示 CPU（总/分核/负载）、内存、网络速率、磁盘用量折线图与进程列表（可排序、搜索、发送 TERM/KILL 信号）。
- 🎨 **4 套内置主题**：Desert Rose / Ocean Depths / Modern Minimalist / Arctic Frost，全站界面与终端配色一键切换并持久化。
- ⚡ **快捷命令片段 & 主机分组标签**：支持按分组折叠与标签/关键字快速检索主机；内置常用运维 Snippets，支持一键直接执行或粘贴到当前活动终端。
- 🛡️ **全链路安全设计**：PBKDF2-HMAC-SHA256 管理员密码验证、登录后 Session ID 轮换、HttpOnly Cookie、`X-CSRFToken` 校验、安全响应头与防命令注入探测。
- 📦 **零依赖单二进制部署**：前端 React + Vite + Tailwind CSS 产物通过 `rust-embed` 直接嵌入 Rust 二进制，支持基于 `rustls` 的原生 HTTPS 监听。

## 🛠️ 技术栈

- **Backend**: Rust, Axum 0.8, Tokio, `russh` (SSH2), `russh-sftp` (SFTP), `rusqlite` (SQLite bundled), `aes-gcm`, `rust-embed`, `axum-server` (`rustls`)
- **Frontend**: React 19, TypeScript, Vite, Tailwind CSS v4, `@xterm/xterm`, `lucide-react`

## 🚀 快速开始

### 1. 构建前端并运行 Rust 服务

```bash
# 1. 构建前端静态资源（将输出到 frontend/dist 并自动嵌入 Rust 二进制）
cd frontend && bun install && bun run build && cd ..

# 2. 编译并启动服务
cargo run --release
```

### 2. 使用 Docker 运行（三阶段构建）

```bash
docker compose up -d --build
```

### 3. 访问工作台

浏览器打开 `http://localhost:8000`

首次访问且尚未设置登录凭据时，页面会自动显示「初始化注册」表单：请自行设置管理员用户名与密码（密码至少 6 位），注册成功后自动登录。凭据以 PBKDF2-HMAC-SHA256 哈希保存在 SQLite `settings` 表中，不再使用任何内置默认账号或密码。

### 4. 忘记密码

在运行中的容器内执行：

```bash
docker exec web-terminal /app/web-terminal reset-password
```

该命令只清除登录账号与密码（`settings` 表中的 `auth_username` / `auth_password_hash`），**保留 `/app/data` 中的其它配置**（主机、命令片段、设置等）。执行后刷新页面即可重新注册新的管理员账号。

## ⚙️ 环境变量

| 变量名 | 默认值 | 说明 |
| --- | --- | --- |
| `BIND_HOST` | `0.0.0.0` | 监听地址 |
| `PORT` | `8000` | 监听端口 |
| `DB_PATH` | `data/web_terminal.db` | SQLite 数据库文件路径 |
| `MASTER_KEY` | *(空)* | AES-256-GCM 主密钥（支持 64 位 hex 或任意口令；未设置时自动持久化到 `MASTER_KEY_FILE`） |
| `MASTER_KEY_FILE` | `data/.master.key` | 自动生成主密钥的存储路径 |
| `SESSION_TTL_SECS` | `28800` | 会话有效期（秒，默认 8 小时） |
| `USE_HTTPS` | `false` | 是否启用 HTTPS |
| `SSL_CERT_PATH` | `certs/cert.pem` | TLS 证书路径 |
| `SSL_KEY_PATH` | `certs/key.pem` | TLS 私钥路径 |
| `LOCAL_SSH_HOST` | `127.0.0.1` | 首次启动自动创建的「本机」主机地址 |
| `LOCAL_SSH_PORT` | `22` | 「本机」主机 SSH 端口 |
| `LOCAL_SSH_USER` | `root` | 「本机」主机用户名 |
| `LOCAL_SSH_PASSWORD` | `default_password` | 「本机」主机密码（与容器内置 sshd 一致） |
| `TERMINAL_SESSION_TTL_SECS` | `86400` | 终端会话空闲保留时长（秒，无浏览器连接时） |
| `TERMINAL_MAX_SESSIONS` | `24` | 同时保留的终端会话上限 |

## 🧪 运行测试

```bash
cargo test
```

## 📄 许可证

MIT License
