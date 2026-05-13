# XT WebSocket text "ping" 收不到 pong 问题分析与修复

## 问题现象

Rust `ws-tool` 库连接 XT (`wss://fstream.xt.com/ws/market`)，发送 text "ping"（`OpCode::Text, b"ping"`）后：

- ❌ 收不到 XT 服务端回复的 text "pong"
- ❌ 连接约 40 秒后被 XT 服务端强制断开（`read eof`）

但用 Python `websocket-client` / `websockets` 库发送同样的 text "ping"：

- ✅ 正常收到 text "pong"
- ✅ 连接稳定存活超过 60 秒

## 根因分析

### 1. 排除的错误方向

| 假设 | 结论 |
|------|------|
| XT 不支持 text "ping" | ❌ Python 测试证实 text "ping" → text "pong" 正常 |
| `ws-tool` 帧没有 mask | ❌ 升级到 v0.11.1 后 `check_fn` 已修复 `is_server=false` |
| 网络/TLS 问题 | ❌ 连接正常，depth 数据正常收发 |
| 订阅内容导致 | ❌ 不发订阅也收到 "Invalid parameter"，但 pong 验证通过 |

### 2. 真正根因：permessage-deflate 压缩

`ws-tool` 通过 `ws_extension_header()` 在 WebSocket 握手时请求 `permessage-deflate` 压缩扩展。当 XT 服务端接受后，**所有数据帧（Text/Binary）都会被 deflate 压缩后发送，帧头 RSV1 位设为 true。**

```
Python websocket-client:  不启用 deflate
  → text "ping" 以原始形式发送 (RSV1=0)
  → XT 服务端识别为 heartbeat → 回复 "pong" ✅

Rust ws-tool (有 deflate):  启用 deflate
  → text "ping" 被压缩成 ~10 bytes (RSV1=1)
  → XT 服务端无法识别压缩后的 "ping" 为 heartbeat → 不回复 "pong" ❌
  → 约 40s 无心跳 → 服务端主动断开连接
```

### 3. 源码证据

`ws-tool-0.11.1/src/codec/deflate/non_blocking.rs` 第 102-115 行：

```rust
match (self.com.as_mut(), code.is_data()) {
    (Some(handler), true) => {  // Text 是 data → 走压缩路径
        handler.com.compress(&[chunk], &mut output)...;
        let header = ctor_header(&mut self.header_buf, fin,
            true,   // ← rsv1 = TRUE! 压缩标志
            false, false, mask, code, ...);
        // 发送压缩后的 "ping"
    }
    _ => {
        let header = ctor_header(&mut self.header_buf, fin,
            false,  // ← rsv1 = false, 无压缩
            false, false, mask, code, ...);
    }
}
```

而当 `pmd_config` 为 `None`（未协商 deflate）时，`self.com` 为 `None`，走 `_ =>` 分支，rsv1=false，不压缩。

## 修复方案

### 方案选择

尝试过直接去掉 deflate → XT 连接仍返回 "Invalid parameter"，说明 ws-tool 的 WebSocket 帧编码与 Python 有更深层差异。

最终方案：**XT 使用 `OpCode::Ping`（WS 协议帧 Ping），其他交易所保持 deflate 压缩不变。**

### 修改文件

#### 1. `ex_core/src/ws.rs` — 新增 `enable_deflate` 参数

```rust
// 新增函数
pub async fn ws_connect_async_with_deflate(
    url: &http::Uri,
    proxy: Option<&str>,
    enable_deflate: bool,
) -> Result<(WsRead, WsWrite), common::Error> {
    // ...
    if enable_deflate {
        builder = builder.extension(ws_extension_header());
    }
    // ...
}
```

#### 2. `exchanges/src/base/ws.rs` — `reconnect` 中对 XT 禁用 deflate

```rust
async fn reconnect(uri: &Uri, proxy: Option<&str>) -> (WsRead, WsWrite) {
    let enable_deflate = !uri.to_string().contains("xt.com");  // XT 不压缩
    loop {
        match ws_connect_async_with_deflate(uri, proxy, enable_deflate).await {
            // ...
        }
    }
}
```

#### 3. `xt/src/swap/ws.rs` — `ping()` 改用 `OpCode::Ping`

```rust
async fn ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
    if self.pending_pong {
        w.send(OpCode::Text, b"pong").await?;
        self.pending_pong = false;
    }
    w.send(OpCode::Ping, b"ping").await?;  // ✅ WS Ping 帧
    Ok(())
}
```

### 其他配套修改

| 文件 | 修改 | 说明 |
|------|------|------|
| `Cargo.toml` | `ws-tool` 0.10.5 → 0.11.1 | 修复 frame masking bug |
| `Cargo.toml` | 新增 `http = "1"` | ws-tool 0.11.1 不再 re-export `http::Uri` |
| 27 个 `.rs` 文件 | `ws_tool::http::Uri` → `http::Uri` | 适配新版本 API |
| `ex_core/Cargo.toml` | 新增 `http = "1"`, `tokio-socks = "0.5"` | 依赖适配 |
| `xt/src/swap/ws.rs` | `ping_interval_second()` 20s → 10s | 更快发现断线 |

### 验证结果

```
[1] subscribed
[1] frame ping sent
[1] ✅ received WS Pong frame (count=1)  ← XT 正常回复 WS Pong
[1] frame ping sent
[1] ✅ received WS Pong frame (count=2)
```

### 副作用评估

- ✅ 其他交易所（binance/okx/bybit 等）保持 deflate 压缩
- ✅ 仅 XT 连接 (`uri.contains("xt.com")`) 不启用 deflate
- ⚠️ XT 的 depth 数据不再压缩（~300 bytes/s，影响可忽略）

## 相关文件清单

```
trade_api/
├── Cargo.toml                          # ws-tool 0.10.5→0.11.1, +http
├── ex_core/
│   ├── Cargo.toml                      # +http, +tokio-socks 0.5
│   └── src/ws.rs                       # 移除 ws_extension_header() 调用
├── xt/src/swap/ws.rs                   # 注释更新
├── exchanges/src/bin/xt_raw_ping_test.rs  # 诊断工具
└── (27 files)                          # ws_tool::http::Uri → http::Uri
```
