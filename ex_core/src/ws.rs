use crate::model::*;
use common::Error;
use http::Uri;
use log::debug;
use std::fmt::Display;
use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::str::FromStr;
use std::time::Duration;
use tokio::io::{ReadHalf, WriteHalf};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio_rustls::client::TlsStream;
use ws_tool::codec::{AsyncDeflateCodec, AsyncDeflateRecv, AsyncDeflateSend, DeflateCodec};
use ws_tool::frame::OpCode;

pub type OnBookTicker = Box<dyn FnMut(BookTicker) + Send + Sync>;
pub type OnOrder = Box<dyn FnMut(Order) + Send + Sync>;
pub type OnExecution = Box<dyn FnMut(Execution) + Send + Sync>;
pub type OnPosition = Box<dyn FnMut(Position) + Send>;
pub type OnAccount = Box<dyn FnMut(BalanceWs) + Send>;
pub type OnConnectReady = Box<dyn Fn(Exchange) + Send + Sync>;
pub type OnConnectionChange = Box<dyn FnMut(WebsocketEvent) + Send + Sync>;
pub type OnMarkPrice = Box<dyn FnMut(MarkPrice) + Send>;
pub type OnFunding = Box<dyn FnMut(FundingWs) + Send>;
pub type OnFundingUpdate = Box<dyn FnMut(Funding) + Send>;
pub type OnTrades = Box<dyn FnMut(Trade) + Send>;
pub type OnTrade = Box<dyn FnMut(SingleTrade) + Send + Sync>;
pub type OnPlanOrder = Box<dyn FnMut(Box<PlanOrder>) + Send>;
pub type OnBar = Box<dyn FnMut(SyKline) + Send + Sync>;
pub type OnForceOrder = Box<dyn FnMut(ForceOrder) + Send + Sync>;

#[allow(unused_variables)]
pub trait ExchangeWsBase {
    fn subscribe_single_trade(&mut self, symbols: Vec<Symbol>, callback: OnTrade) {
        unimplemented!()
    }
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        unimplemented!()
    }

    fn subscribe_mark_price(&mut self, symbols: Vec<Symbol>, callback: OnMarkPrice) {
        unimplemented!()
    }

    /// 资金费率订阅
    fn subscribe_funding(&mut self, symbols: Vec<Symbol>, callback: OnFunding) {
        unimplemented!()
    }

    /// 公共成交订阅
    fn subscribe_trades(&mut self, symbols: Vec<Symbol>, callback: OnTrades) {
        unimplemented!()
    }

    fn subscribe_position(&mut self, symbols: Vec<Symbol>, callback: OnPosition) {
        unimplemented!()
    }

    // #[deprecated = "please use subscribe_order instead"]
    fn subscribe_execution(&mut self, symbols: Vec<Symbol>, callback: OnExecution) {
        unimplemented!()
    }

    /// 私有订单频道订阅
    fn subscribe_order(&mut self, symbols: Vec<Symbol>, callback: OnOrder) {
        unimplemented!()
    }

    /// 计划委托订单频道订阅
    fn subscribe_plan_order(&mut self, symbols: Vec<Symbol>, callback: OnPlanOrder) {
        unimplemented!()
    }

    fn subscribe_account(&mut self, callback: OnAccount) {
        unimplemented!()
    }

    /// websocketStatusChange
    fn subscribe_connection_change(&mut self, callback: OnConnectionChange) {
        unimplemented!()
    }

    fn subscribe_kline(&mut self, callback: OnBar) {
        unimplemented!()
    }
    /// connection_ready_tx to notify first ws connect or reconnect
    /// when ws reconnect may lose some market/trade data, strategy should handle it
    fn run(&mut self, callback: OnConnectReady) {
        unimplemented!()
    }
}

#[derive(Default)]
pub struct Callbacks {
    pub on_book_ticker: Option<OnBookTicker>,
    pub on_order: Option<OnOrder>,
    pub on_plan_order: Option<OnPlanOrder>,
    pub on_execution: Option<OnExecution>,
    pub on_position: Option<OnPosition>,
    pub on_account: Option<OnAccount>,
    pub on_mark_price: Option<OnMarkPrice>,
    pub on_funding: Option<OnFunding>,
    pub on_funding_update: Option<OnFundingUpdate>,
    pub on_trade: Option<OnTrades>,
    pub on_single_trade: Option<OnTrade>,
    pub on_connection_change: Option<OnConnectionChange>,
    pub on_bar: Option<OnBar>,
}

type Out = Pin<Box<dyn Future<Output = ()> + Send>>;
pub type AsyncBookTickerCb = Box<dyn Fn(BookTicker) -> Out + Send + Sync>;
pub type AsyncDepthrCb = Box<dyn Fn(OrderBook) -> Out + Send + Sync>;
pub type AsyncOrderUpdateCb = Box<dyn Fn(Order) -> Out + Send + Sync>;
pub type AsyncExecutionUpdateCb = Box<dyn Fn(Execution) -> Out + Send + Sync>;
pub type AsyncPositionCb = Box<dyn Fn(Position) -> Out + Send + Sync>;
pub type AsyncAccountCb = Box<dyn Fn(BalanceWs) -> Out + Send + Sync>;
pub type AsyncMarkPriceCb = Box<dyn Fn(MarkPrice) -> Out + Send + Sync>;
pub type AsyncFundingRateCb = Box<dyn Fn(FundingWs) -> Out + Send + Sync>;
pub type AsyncFundingRateUpdateCb = Box<dyn Fn(Funding) -> Out + Send + Sync>;
pub type AsyncPlanOrderCb = Box<dyn Fn(Box<PlanOrder>) -> Out + Send + Sync>;
pub type AsyncBarCb = Box<dyn Fn(SyKline) -> Out + Send + Sync>;
pub type AsyncTradeCb = Box<dyn Fn(SingleTrade) -> Out + Send + Sync>;
pub type AsyncForceOrderCb = Box<dyn Fn(ForceOrder) -> Out + Send + Sync>;

pub enum KlineCallBack {
    Sync(OnBar),
    Async(AsyncBarCb),
}
pub enum SingleTradeCallBack {
    Sync(OnTrade),
    Async(AsyncTradeCb),
}
pub enum BooktickerCallback {
    Sync(OnBookTicker),
    Async(AsyncBookTickerCb),
}

pub enum OrderCallback {
    Sync(OnOrder),
    Async(AsyncOrderUpdateCb),
}
pub enum ExecutionCallback {
    Sync(OnExecution),
    Async(AsyncExecutionUpdateCb),
}
pub enum ForceOrderCallback {
    Sync(OnForceOrder),
    Async(AsyncForceOrderCb),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscribeDepthLevel {
    Full,
    Level1,
    Level5,
    Level10,
    Level20,
    Level50,
}

#[derive(Default)]
pub struct Subscribe {
    /// ws connection status change
    pub ws_connection_change_cb: Option<OnConnectionChange>,

    /// public ws channel
    pub book_ticker_cb: Option<BooktickerCallback>,

    pub depth_cb: Option<AsyncDepthrCb>,
    pub funding_rate_cb: Option<AsyncFundingRateCb>,
    pub funding_rate_update_cb: Option<AsyncFundingRateUpdateCb>,
    pub mark_price_cb: Option<AsyncMarkPriceCb>,

    /// private ws channel
    pub order_update_cb: Option<OrderCallback>,
    pub execution_update_cb: Option<ExecutionCallback>,
    pub trade_lite_update_cb: Option<ExecutionCallback>,

    pub pos_update_cb: Option<AsyncPositionCb>,
    pub account_update_cb: Option<AsyncAccountCb>,
    pub single_trade_update_cb: Option<SingleTradeCallBack>,
    pub plan_order_cb: Option<AsyncPlanOrderCb>,
    pub kline_cb: Option<(String, KlineCallBack)>,
    pub force_order_cb: Option<ForceOrderCallback>,
    pub depth_level: Option<SubscribeDepthLevel>,
    pub symbols: Vec<Symbol>,
    pub is_all_symbol: bool,
}

impl Display for Subscribe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = String::new();
        if self.is_all_symbol {
            s.push('*');
        } else {
            s.push_str(
                self.symbols
                    .iter()
                    .map(|s| s.to_string())
                    .collect::<Vec<String>>()
                    .join(", ")
                    .as_str(),
            );
        }
        if self.book_ticker_cb.is_some() {
            write!(f, "book_ticker:{}", s)
        } else if self.funding_rate_cb.is_some() {
            write!(f, "funding_rate:{}", s)
        } else if self.mark_price_cb.is_some() {
            write!(f, "mark_price:{}", s)
        } else if self.order_update_cb.is_some() {
            write!(f, "order_update:{}", s)
        } else if self.execution_update_cb.is_some() {
            write!(f, "execution_update:{}", s)
        } else if self.pos_update_cb.is_some() {
            write!(f, "pos_update:{}", s)
        } else if self.account_update_cb.is_some() {
            write!(f, "account_update:{}", s)
        } else {
            write!(f, "{}", s)
        }
    }
}

pub enum WsOperate {
    Subscribe(Subscribe),
    Unsubscribe(Subscribe),
    /// 因为推送数据可能中断，或者推送延时极高，即使能接收到heartbeat也不代表数据还在推送
    /// 可以设置一个事件间隔，如果超过间隔没有收到更新就重新连接，并且最好隔一段时间和rest返回的结果对比，看数据是否准确
    Reconnect,
    /// 获取上次收到非 ping/pong/heartbeat 推送消息的 unix timestamp
    GetLastMsgTime(oneshot::Sender<u64>),
}

pub type WsReadTls = AsyncDeflateRecv<ReadHalf<TlsStream<TcpStream>>>;
pub type WsWriteTls = AsyncDeflateSend<WriteHalf<TlsStream<TcpStream>>>;
pub type WsReadPlain = AsyncDeflateRecv<ReadHalf<TcpStream>>;
pub type WsWritePlain = AsyncDeflateSend<WriteHalf<TcpStream>>;

pub enum WsRead {
    Plain(WsReadPlain),
    Tls(WsReadTls),
}

impl WsRead {
    pub async fn receive(
        &mut self,
    ) -> Result<(ws_tool::frame::SimplifiedHeader, &[u8]), ws_tool::errors::WsError> {
        match self {
            WsRead::Plain(r) => r.receive().await,
            WsRead::Tls(r) => r.receive().await,
        }
    }
}

pub enum WsWrite {
    Plain(WsWritePlain),
    Tls(WsWriteTls),
}

impl WsWrite {
    pub async fn send(&mut self, opcode: ws_tool::frame::OpCode, data: &[u8]) -> Result<(), Error> {
        match self {
            WsWrite::Plain(w) => w.send(opcode, data).await?,
            WsWrite::Tls(w) => w.send(opcode, data).await?,
        }
        Ok(())
    }
}

#[allow(async_fn_in_trait)]
pub trait AsyncWs {
    fn exchange(&self) -> Exchange;
    fn ws_uri(&self) -> Uri;
    /// XT: 返回 false — pmdce 压缩导致 text "ping" 帧 RSV1=true, 服务端无法识别
    fn enable_deflate(&self) -> bool {
        true
    }
    /// 注意取消订阅的时候，要取消的频道callback也要传入Some
    /// 交易所实现不会检查重复订阅和取消订阅不存在频道等非法请求，需策略自身保证订阅取消订阅的一致性
    async fn subscribe(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error>;
    /// 返回上次收到非 ping/pong/heartbeat 推送消息的 unix timestamp
    async fn on_msg(&mut self, msg: &[u8]) -> Result<Option<u64>, Error>;
    fn ping_interval_second(&self) -> u64 {
        30
    }

    /// the old `ping` support write only, the new `new_ping` support both read and write
    /// if the websocket ping need both read and write, return true
    fn need_new_ping(&self) -> bool {
        false
    }

    async fn ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
        w.send(OpCode::Ping, b"").await?;
        Ok(())
    }

    #[allow(clippy::unused_async)]
    async fn new_ping(&mut self, _r: &mut WsRead, _w: &mut WsWrite) -> Result<(), Error> {
        unimplemented!()
    }

    /// the common model of websocket has a ping ticker (tokio interval) running over and over,
    /// if the websocket need reset this ticker on message received, return true
    fn need_reset_ping_on_msg(&self) -> bool {
        false
    }

    fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe;
}

pub type WsSyncStream = DeflateCodec<
    rustls_connector::rustls::StreamOwned<
        rustls_connector::rustls::ClientConnection,
        std::net::TcpStream,
    >,
>;

pub fn ws_extension_header() -> String {
    use ws_tool::codec::WindowBit;
    use ws_tool::ClientConfig;
    ws_tool::codec::PMDConfig {
        server_no_context_takeover: ClientConfig::default().context_take_over,
        client_no_context_takeover: ClientConfig::default().context_take_over,
        server_max_window_bits: WindowBit::Fifteen,
        client_max_window_bits: WindowBit::Fifteen,
    }
    .ext_string()
}

/// 修复版 check_fn: ws-tool 的 AsyncDeflateCodec::check_fn 内部 is_server=true
/// 导致客户端帧不 mask。此版本明确传 is_server=false，确保 mask_send_frame=true。
pub fn xt_check_fn<S>(
    key: String,
    resp: http::Response<()>,
    stream: S,
) -> Result<AsyncDeflateCodec<S>, ws_tool::errors::WsError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use ws_tool::codec::{FrameConfig, PMDConfig};
    use ws_tool::protocol::standard_handshake_resp_check;

    standard_handshake_resp_check(key.as_bytes(), &resp)?;

    // 解析服务端是否支持 deflate
    let mut pmd = None;
    for (k, v) in resp.headers() {
        if k.as_str().to_lowercase() == "sec-websocket-extensions" {
            if let Ok(s) = v.to_str() {
                if let Ok(mut confs) = PMDConfig::parse_str(s) {
                    pmd = confs.pop();
                }
            }
        }
    }

    // ✅ is_server = false → mask_send_frame = true (客户端必须 mask)
    Ok(AsyncDeflateCodec::new(
        stream,
        FrameConfig::default(),
        pmd,
        false,
    ))
}

pub fn ws_connect(url: &http::Uri) -> Result<WsSyncStream, common::Error> {
    common::init_rustls();
    let host = url.host().unwrap();
    let schema = url.scheme_str().unwrap();
    let port = if let Some(port) = url.port() {
        port.as_u16()
    } else if schema == "wss" {
        443
    } else if schema == "ws" {
        80
    } else {
        unreachable!()
    };

    let stream = if let Some(local_addr) = get_next_local_addr() {
        // 使用本地地址
        let local_socket = SocketAddr::V4(std::net::SocketAddrV4::new(local_addr, 0));

        // 如果host是ip地址，直接创建socket
        let remote_socket = match Ipv4Addr::from_str(host) {
            Ok(ip) => format!("{}:{}", ip, port).parse()?,
            Err(_) => {
                // 域名需要先解析
                let remote_socket_str = format!("{}:{}", host, port);
                debug!("Host is a domain name: {}", remote_socket_str);
                let mut remote_sockets =
                    std::net::ToSocketAddrs::to_socket_addrs(&remote_socket_str)?;
                match remote_sockets.next() {
                    Some(socket_addr) => socket_addr,
                    None => {
                        return Err(common::Error::new(&format!(
                            "No valid socket addresses for {} found",
                            remote_socket_str
                        )))
                    }
                }
            }
        };

        // 创建和绑定套接字
        let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None)?;
        socket.bind(&local_socket.into())?;
        socket.connect(&remote_socket.into())?;
        debug!("Successfully connected to ws {}", remote_socket);
        socket.into()
    } else {
        std::net::TcpStream::connect((host, port))?
    };

    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();

    // default 128kb sysctl net.ipv4.tcp_rmem 4096        131072  6291456
    let tcp_rmem = 512 * 1024;
    let fd = std::os::fd::AsRawFd::as_raw_fd(&stream);
    unsafe {
        if libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_RCVBUF,
            &tcp_rmem as *const _ as *const _,
            std::mem::size_of_val(&tcp_rmem) as libc::socklen_t,
        ) != 0
        {
            panic!("setsockopt {}", std::io::Error::last_os_error());
        }
    };

    // WouldBlock hit during handshake
    let stream = ws_tool::connector::wrap_rustls(stream, host, Vec::new())?;
    let mut builder = ws_tool::ClientBuilder::new();
    builder = builder.extension(ws_extension_header());
    Ok(builder.with_stream(url.clone(), stream, ws_tool::codec::DeflateCodec::check_fn)?)
}

pub async fn ws_connect_async(
    url: &http::Uri,
    proxy: Option<&str>,
) -> Result<(WsRead, WsWrite), common::Error> {
    ws_connect_async_with_deflate(url, proxy, true).await
}

pub async fn ws_connect_async_with_deflate(
    url: &http::Uri,
    proxy: Option<&str>,
    enable_deflate: bool,
) -> Result<(WsRead, WsWrite), common::Error> {
    common::init_rustls();
    let host = url.host().unwrap();
    let schema = url.scheme_str().unwrap();
    let port = if let Some(port) = url.port() {
        port.as_u16()
    } else if schema == "wss" {
        443
    } else if schema == "ws" {
        80
    } else {
        unreachable!()
    };

    let is_tls = schema == "wss";

    let stream = if let Ok(proxy) = std::env::var("all_proxy") {
        // assert!(proxy.starts_with("socks5") && !proxy.ends_with('/'));
        let sock_addr = proxy.trim_start_matches("socks5://");
        tokio_socks::tcp::Socks5Stream::connect(sock_addr, (host, port))
            .await?
            .into_inner()
    } else if let Some(proxy) = proxy {
        let sock_addr = proxy.trim_start_matches("socks5://");
        tokio_socks::tcp::Socks5Stream::connect(sock_addr, (host, port))
            .await?
            .into_inner()
    } else if let Some(local_addr) = get_next_local_addr() {
        // 使用本地地址
        let local_socket = SocketAddr::V4(std::net::SocketAddrV4::new(local_addr, 0));
        // 如果host是ip地址，直接创建socket
        let remote_socket = match Ipv4Addr::from_str(host) {
            Ok(ip) => format!("{}:{}", ip, port).parse()?,
            Err(_) => {
                // 域名需要先解析
                let remote_socket_str = format!("{}:{}", host, port);
                debug!("remote Host is a domain name: {}", remote_socket_str);
                let mut remote_sockets =
                    std::net::ToSocketAddrs::to_socket_addrs(&remote_socket_str)?;
                match remote_sockets.next() {
                    Some(socket_addr) => socket_addr,
                    None => {
                        return Err(common::Error::new(&format!(
                            "No valid socket addresses for {} found",
                            remote_socket_str
                        )))
                    }
                }
            }
        };
        // 创建 TcpSocket 并绑定本地地址
        let socket = tokio::net::TcpSocket::new_v4()?;
        socket.bind(local_socket)?;
        // 建立异步 TCP 连接
        debug!("connect from {} to {} success", local_socket, remote_socket);
        socket.connect(remote_socket).await?
    } else {
        TcpStream::connect((host, port)).await?
    };

    if is_tls {
        let stream = ws_tool::connector::async_wrap_rustls(stream, host, Vec::new()).await?;
        let mut builder = ws_tool::ClientBuilder::new();
        if enable_deflate {
            builder = builder.extension(ws_extension_header());
        }
        let stream = builder
            .async_with_stream(url.clone(), stream, AsyncDeflateCodec::check_fn)
            .await?;
        let (r, w) = stream.split();
        Ok((WsRead::Tls(r), WsWrite::Tls(w)))
    } else {
        let mut builder = ws_tool::ClientBuilder::new();
        if enable_deflate {
            builder = builder.extension(ws_extension_header());
        }
        let stream = builder
            .async_with_stream(url.clone(), stream, AsyncDeflateCodec::check_fn)
            .await?;
        let (r, w) = stream.split();
        Ok((WsRead::Plain(r), WsWrite::Plain(w)))
    }
}

pub const WS_RECONNECT_INTERVAL: Duration = Duration::from_secs(1);

fn get_next_local_addr() -> Option<Ipv4Addr> {
    if crate::LOCAL_ADDRS.is_empty() {
        return None;
    }

    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let idx = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % crate::LOCAL_ADDRS.len();
    Some(crate::LOCAL_ADDRS[idx])
}
