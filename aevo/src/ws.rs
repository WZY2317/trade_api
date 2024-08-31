#![allow(unused)]
use super::prelude::*;
use crate::{
    common::deserialize_option_num,
    consts,
    model::{
        self, AevoWsFill, AevoWsFillResult, AevoWsOrder, AevoWsOrderList, AevoWsPositionList,
        AevoWsTickerList, AevoWsTrade,
    },
};
use ex_core::{
    ws::{Callbacks, ExchangeWsBase},
    OnBookTicker, OnConnectReady, OnConnectionChange, OnFunding, OnMarkPrice, OnOrder, OnPlanOrder,
    OnPosition, OnTrades,
};
use rustc_hash::FxHashSet;
use ws_tool::{frame::OpCode, http::Uri};

#[derive(Serialize, Deserialize, PartialEq, Eq, Hash, Clone, Debug)]
pub(crate) enum WsOp {
    #[serde(rename = "channels")]
    Channels,
    #[serde(rename = "ping")]
    Ping,
    #[serde(rename = "auth")]
    Auth,
    #[serde(rename = "subscribe")]
    Subscribe,
    #[serde(rename = "unsubscribe")]
    UnSubscribe,
    Other,
}

#[derive(Serialize, Debug, Clone, Eq, PartialEq, Hash)]
#[serde(untagged)]
pub(crate) enum WsReqParams {
    Empty {},
    Auth { key: String, secret: String },
    Ticker(Vec<String>),
    Orders(Vec<String>),
    Trades(Vec<String>),
    Fills(Vec<String>),
    Positions(Vec<String>),
}

#[derive(Serialize, Debug, Clone, Eq, PartialEq, Hash)]
pub(crate) struct WsReq {
    pub op: WsOp,
    pub data: WsReqParams,
    pub id: u64,
}

impl WsReq {
    #[inline]
    pub fn new(op: WsOp, data: WsReqParams) -> Self {
        Self { op, data, id: 0 }
    }

    pub fn ping() -> Self {
        Self::new(WsOp::Ping, WsReqParams::Empty {})
    }

    pub fn ticker(symbols: Vec<Symbol>) -> Self {
        let channels = symbols
            .into_iter()
            .map(|symbol| {
                format!(
                    "{}{}:PERPETUAL",
                    consts::CHANNEL_TICKER,
                    model::get_aevo_symbol_prefix(&symbol)
                        .ok_or_else(|| common::err!("invalid symbol: {symbol}"))
                        .unwrap()
                )
            })
            .collect();
        Self::new(WsOp::Subscribe, WsReqParams::Ticker(channels))
    }

    pub fn auth(api_key: &str, api_secret: &str) -> Self {
        Self::new(
            WsOp::Auth,
            WsReqParams::Auth {
                key: api_key.to_string(),
                secret: api_secret.to_string(),
            },
        )
    }

    pub fn orders() -> Self {
        Self::new(
            WsOp::Subscribe,
            WsReqParams::Orders(vec![consts::CHANNEL_ORDERS.to_string()]),
        )
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/subcribe-trades
    // Returns matched order details.
    pub fn trades() -> Self {
        Self::new(
            WsOp::Subscribe,
            WsReqParams::Trades(vec![consts::CHANNEL_TRADES.to_string()]),
        )
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/subcribe-fills
    // Returns fills when orders are filled.
    pub fn fills() -> Self {
        Self::new(
            WsOp::Subscribe,
            WsReqParams::Fills(vec![consts::CHANNEL_FILLS.to_string()]),
        )
    }

    pub fn positions() -> Self {
        Self::new(
            WsOp::Subscribe,
            WsReqParams::Positions(vec![consts::CHANNEL_POSITIONS.to_string()]),
        )
    }

    #[inline]
    pub fn to_vec(&self) -> Vec<u8> {
        sonic_rs::to_vec(self).unwrap()
    }
}

#[derive(Deserialize, Debug)]
pub(crate) struct WsRsp {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub data: Option<RawValue>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub write_ts: Option<u64>,
}

#[derive(Default, Debug)]
struct WsPushOrderContext {
    ws_order: Option<AevoWsOrder>,
    last_callback_order: Box<Order>,

    fills: Vec<AevoWsFill>,
}

impl WsPushOrderContext {
    // pub(crate) fn new_from_order(ws_order: AevoWsOrder) -> Self {
    //     let mut ctx: Self = Default::default();
    //     ctx.init_ws_order(ws_order);
    //     ctx
    // }

    fn init_ws_order(&mut self, ws_order: AevoWsOrder) {
        self.last_callback_order = Box::new(Order {
            filled_amount: Decimal::ZERO,
            avg_price: Decimal::ZERO,
            state: OrderState::New,
            fee_ccy: "USDT".to_string(),
            ..ws_order.clone().into()
        });
        self.ws_order = Some(ws_order);
    }

    // pub(crate) fn new_from_fill(fill: AevoWsFill) -> Self {
    //
    // }

    pub(crate) fn update_by_ws_order(&mut self, order: AevoWsOrder) {
        match &mut self.ws_order {
            Some(ws_order) => {
                ws_order.filled_amount = order.filled_amount;
                ws_order.order_status = order.order_status;
            }
            None => {
                self.init_ws_order(order);
            }
        }
    }

    pub(crate) fn update_by_ws_fill(&mut self, fill: AevoWsFill) {
        self.fills.push(fill);
    }

    pub(crate) fn try_produce_push_order(&mut self) -> Option<Box<Order>> {
        let ws_order = self.ws_order.as_ref()?;
        let prefix_mul = ws_order.symbol.prefix_mul;

        let ws_order_filled_amount = prefix_mul.qty2base(ws_order.filled_amount);

        let diff_filled_amount = ws_order_filled_amount - self.last_callback_order.filled_amount;

        if diff_filled_amount > Decimal::ZERO {
            let fill = self.fills.first()?;

            if fill.last_amount > diff_filled_amount {
                // theoretically, this can not happen
                return None;
            }

            let fill = self.fills.pop().unwrap();

            let last_fill_price = prefix_mul.price2base(fill.last_price);
            let last_fill_amount = prefix_mul.qty2base(fill.last_amount);

            self.last_callback_order.last_price = last_fill_price;
            self.last_callback_order.last_amount = last_fill_amount;

            self.last_callback_order.avg_price = (self.last_callback_order.avg_price
                * self.last_callback_order.filled_amount
                + last_fill_price * last_fill_amount)
                .checked_div(self.last_callback_order.filled_amount + last_fill_amount)
                .unwrap();

            self.last_callback_order.filled_amount += last_fill_amount;
            self.last_callback_order.fee += fill.fees;

            if ws_order.order_status.is_finished()
                && ws_order_filled_amount == self.last_callback_order.filled_amount
            {
                self.last_callback_order.state = ws_order.order_status.into();
            } else {
                self.last_callback_order.state = OrderState::PartiallyFilled;
            }

            return Some(self.last_callback_order.clone());
        }

        if ws_order.order_status.is_finished() && diff_filled_amount.is_zero() {
            self.last_callback_order.state = ws_order.order_status.into();
            return Some(self.last_callback_order.clone());
        }
        None
    }

    pub(crate) fn push_finished(&self) -> bool {
        self.last_callback_order.state.is_finished()
    }

    pub(crate) fn finished_too_long(&self) -> bool {
        let ws_ord = match &self.ws_order {
            Some(ws_ord) => ws_ord,
            None => {
                return false;
            }
        };

        ws_ord.order_status.is_finished()
            && common::time_ns() as u64 - ws_ord.create_time_ns >= 120_000_000_000
    }
}

pub struct AevoWs {
    id: u64,
    url: Uri,
    api_key: String,
    api_secret: String,
    callbacks: Callbacks,
    subscribes: FxHashSet<WsReq>,
    contains_private_channel: bool,
    ws: Option<ex_core::WsSyncStream>,

    order_contexts: rustc_hash::FxHashMap<String, WsPushOrderContext>,
    last_order_time_ns: u64,
    last_check_order_contexts_time_ns: u64,

    sub_order_symbols: FxHashSet<Symbol>,
    sub_fill_symbols: FxHashSet<Symbol>,
}

impl AevoWs {
    pub fn new(config: &ExConfig) -> Self {
        Self {
            id: 0,
            api_key: config.key.clone(),
            api_secret: config.secret.clone(),
            url: consts::AEVO_WS_END_POINT.parse().unwrap(),
            callbacks: Callbacks::default(),
            subscribes: FxHashSet::default(),
            contains_private_channel: false,
            ws: None,
            order_contexts: Default::default(),
            last_order_time_ns: common::time_ns() as u64,
            last_check_order_contexts_time_ns: common::time_ns() as u64,
            sub_order_symbols: Default::default(),
            sub_fill_symbols: Default::default(),
        }
    }

    fn connect(&mut self) -> Result<(), Error> {
        self.ws = Some(ex_core::ws_connect(&self.url)?);
        Ok(())
    }

    fn send_auth(&mut self) -> Result<(), Error> {
        let ws = self.ws.as_mut().unwrap();
        if self.contains_private_channel {
            let auth = WsReq::auth(&self.api_key, &self.api_secret);
            ws.send(OpCode::Text, &sonic_rs::to_vec(&auth)?)?;

            let (_, msg) = ws.receive()?;
            let msg = sonic_rs::from_slice::<WsRsp>(msg)?;
            if let Some(err) = msg.error {
                if !err.is_empty() {
                    return Err(Error::new(&format!("{:?} {err:?}", msg.channel)));
                }
            }
        }
        Ok(())
    }

    fn send_subs(&mut self) -> Result<(), Error> {
        let ws = self.ws.as_mut().unwrap();
        for req in &self.subscribes {
            let mut req = req.clone();
            self.id += 1;
            req.id = self.id;
            ws.send(OpCode::Text, &sonic_rs::to_vec(&req)?)?;
        }
        Ok(())
    }

    fn check_order_contexts(&mut self, time_ns: u64) {
        if time_ns
            .checked_sub(self.last_check_order_contexts_time_ns)
            .unwrap_or_default()
            <= 120_000_000_000
        {
            return;
        }

        self.last_check_order_contexts_time_ns = self.last_order_time_ns;

        let mut to_delete_order_id = Vec::new();

        for ctx in self.order_contexts.values() {
            if ctx.finished_too_long() {
                to_delete_order_id.push(
                    ctx.ws_order
                        .as_ref()
                        .map(|ord| ord.order_id.clone())
                        .unwrap_or_default(),
                );
            }
        }

        for order_id in to_delete_order_id {
            if let Some(ctx) = self.order_contexts.remove(&order_id) {
                log::warn!("{EXCHANGE} deleted abnormal order context: {ctx:?}");
            }
        }
    }

    fn handle_one_msg(&mut self) -> Result<(), Error> {
        let ws = self.ws.as_mut().unwrap();

        let (header, data) = match ws.receive() {
            Ok(x) => x,
            Err(ws_tool::errors::WsError::IOError(ref err)) => {
                if err.kind() == std::io::ErrorKind::WouldBlock {
                    ws.send(OpCode::Text, &WsReq::ping().to_vec())?;
                    self.check_order_contexts(common::time_ns() as u64);
                    return Ok(());
                }
                return Err(Error::new(&err.to_string()));
            }
            Err(err) => {
                return Err(Error::new(&err.to_string()));
            }
        };

        let code = header.code;
        if code == OpCode::Ping {
            ws.send(OpCode::Pong, &[])?;
            return Ok(());
        }
        if code == OpCode::Close {
            return Err(Error::new("Server closed connection"));
        }
        if code != OpCode::Text && code != OpCode::Binary {
            return Ok(());
        }

        debug_assert!(code == OpCode::Text || code == OpCode::Binary);

        let msg = sonic_rs::from_slice::<WsRsp>(data)?;

        if let Some(err) = msg.error {
            if !err.is_empty() {
                return Err(Error::new(&format!("channel: {:?} {err:?}", msg.channel)));
            }
        }

        if msg.channel.is_none() {
            return Ok(());
        }

        let channel = msg.channel.unwrap();
        let json_raw_value = msg.data.unwrap();
        let json_str = json_raw_value.get();

        if channel.starts_with(consts::CHANNEL_TICKER) {
            if let Some(cb) = self.callbacks.on_book_ticker.as_mut() {
                let ticker_list = sonic_rs::from_str::<AevoWsTickerList>(json_str)?;
                for ticker in ticker_list.tickers.into_iter() {
                    let timestamp = ticker_list.timestamp / 1_000_000;

                    let mut bookticker: BookTicker = ticker.clone().into();
                    bookticker.remote_time_ms = timestamp;
                    bookticker.local_time_ns = common::time_ns();

                    cb(bookticker);

                    if let Some(cb) = self.callbacks.on_mark_price.as_mut() {
                        cb(ex_core::model::MarkPrice {
                            time_ms: timestamp,
                            ..ticker.into()
                        });
                    }
                }
            }
        } else if channel == consts::CHANNEL_ORDERS {
            if let Some(cb) = self.callbacks.on_order.as_mut() {
                log::trace!("order channel json_str: {}", json_str);
                let order_list = sonic_rs::from_str::<AevoWsOrderList>(json_str)?;
                for order in order_list.orders.into_iter() {
                    let symb: Symbol = order.symbol.clone().into();
                    if !self.sub_order_symbols.contains(&symb) {
                        continue;
                    }

                    self.last_order_time_ns = order.create_time_ns;

                    log::debug!("{EXCHANGE} ws order: {order:?}");
                    let order_ctx = self
                        .order_contexts
                        .entry(order.order_id.clone())
                        .or_default();
                    order_ctx.update_by_ws_order(order);
                    log::debug!("order_ctx after update_by_order: {order_ctx:?}");
                    while let Some(push_order) = order_ctx.try_produce_push_order() {
                        log::debug!("order_ctx after produce: {order_ctx:?}");
                        cb(*push_order);

                        if order_ctx.push_finished() {
                            let order_id = order_ctx.last_callback_order.order_id.clone();
                            let removed = self.order_contexts.remove(&order_id);
                            log::debug!("{EXCHANGE} remove order ctx: {removed:?}");
                            break;
                        }
                    }
                }
                self.check_order_contexts(self.last_order_time_ns);
            }
        } else if channel == consts::CHANNEL_FILLS {
            let fill = sonic_rs::from_str::<AevoWsFillResult>(json_str)
                .map_err(|err| Error::new(&format!("failed to deserialize AevoWsFill: {err}")))?
                .fill;

            let symb: Symbol = fill.symbol.clone().into();
            if !self.sub_fill_symbols.contains(&symb) {
                return Ok(());
            }
            log::debug!("{EXCHANGE} ws fill: {fill:?}");

            if let Some(cb) = self.callbacks.on_execution.as_mut() {
                cb(fill.clone().into());
            }

            if let Some(cb) = self.callbacks.on_order.as_mut() {
                let order_ctx = self
                    .order_contexts
                    .entry(fill.order_id.clone())
                    .or_default();
                order_ctx.update_by_ws_fill(fill);
                log::debug!("order_ctx after update_by_fill: {order_ctx:?}");
                while let Some(push_order) = order_ctx.try_produce_push_order() {
                    log::debug!("order_ctx after produce: {order_ctx:?}");
                    cb(*push_order);

                    if order_ctx.push_finished() {
                        let order_id = order_ctx.last_callback_order.order_id.clone();
                        let removed = self.order_contexts.remove(&order_id);
                        log::debug!("{EXCHANGE} remove order ctx: {removed:?}");
                        break;
                    }
                }
            }
        } else if channel == consts::CHANNEL_TRADES {
            if let Some(cb) = self.callbacks.on_trade.as_mut() {
                cb(sonic_rs::from_str::<AevoWsTrade>(json_str)?.into());
            }
        } else if channel == consts::CHANNEL_POSITIONS {
            if let Some(cb) = self.callbacks.on_position.as_mut() {
                let position_list = sonic_rs::from_str::<AevoWsPositionList>(json_str)?;
                for position in position_list.positions.into_iter() {
                    cb(position.into());
                }
            }
        }

        Ok(())
    }

    fn start_ws_connection(&mut self, callback: &OnConnectReady) -> Result<(), Error> {
        self.connect()?;
        self.send_auth()?;
        self.send_subs()?;

        (callback)(EXCHANGE);
        if let Some(callback) = &mut self.callbacks.on_connection_change {
            callback(ex_core::WebsocketEvent::Connected(EXCHANGE));
        }

        loop {
            self.handle_one_msg()?;
        }
    }
}

impl ExchangeWsBase for AevoWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        self.subscribes.insert(WsReq::ticker(symbols));
        self.callbacks.on_book_ticker = Some(callback);
    }

    fn subscribe_mark_price(&mut self, _: Vec<Symbol>, callback: OnMarkPrice) {
        self.callbacks.on_mark_price = Some(callback);
    }

    fn subscribe_funding(&mut self, _: Vec<Symbol>, callback: OnFunding) {
        self.callbacks.on_funding = Some(callback);
    }

    /// 公共成交订阅
    fn subscribe_trades(&mut self, symbols: Vec<Symbol>, callback: OnTrades) {
        self.subscribes.insert(WsReq::trades());
        self.callbacks.on_trade = Some(callback);
    }

    fn subscribe_order(&mut self, symbols: Vec<Symbol>, callback: OnOrder) {
        self.contains_private_channel = true;

        self.sub_order_symbols.extend(symbols.clone());
        self.sub_fill_symbols.extend(symbols);

        self.subscribes.insert(WsReq::orders());
        self.subscribes.insert(WsReq::fills());

        self.callbacks.on_order = Some(callback);
    }

    fn subscribe_execution(&mut self, symbols: Vec<Symbol>, callback: ex_core::OnExecution) {
        self.contains_private_channel = true;

        self.sub_fill_symbols.extend(symbols);

        self.subscribes.insert(WsReq::fills());
        self.callbacks.on_execution = Some(callback);
    }

    fn subscribe_plan_order(&mut self, _: Vec<Symbol>, callback: OnPlanOrder) {
        self.contains_private_channel = true;
        self.callbacks.on_plan_order = Some(callback);
    }

    fn subscribe_position(&mut self, _: Vec<Symbol>, callback: OnPosition) {
        self.contains_private_channel = true;
        self.subscribes.insert(WsReq::positions());
        self.callbacks.on_position = Some(callback);
    }

    fn subscribe_connection_change(&mut self, callback: OnConnectionChange) {
        self.callbacks.on_connection_change = Some(callback);
    }

    fn run(&mut self, callback: OnConnectReady) {
        loop {
            if let Err(err) = self.start_ws_connection(&callback) {
                log::error!("error occurred on websocket connection: {err}");
            } else {
                log::info!("websocket connection closed");
            }
            if let Some(callback) = &mut self.callbacks.on_connection_change {
                callback(ex_core::WebsocketEvent::Disconnected(EXCHANGE));
            }
            std::thread::sleep(ex_core::WS_RECONNECT_INTERVAL);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{common::load_config, consts};
    use ex_core::{model::BookTicker, ExchangeWsBase, Symbol};

    use super::AevoWs;

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_ticker() {
        let config = load_config(consts::AEVO_CFG);
        let mut ws = AevoWs::new(&config);

        let symbols = vec![Symbol::new(consts::ETH)];
        let ticker_fun = Box::new(move |book: BookTicker| {
            println!("ticker: {:?}", book);
        });
        ws.subscribe_booktickers(symbols, ticker_fun);

        ws.connect().unwrap();
        ws.send_subs().unwrap();
        for i in 0..5 {
            println!("\niteration: {i}");
            if let Err(err) = ws.handle_one_msg() {
                println!("error occurred on websocket connection: {err}");
                break;
            }
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_orders() {
        let config = load_config(consts::AEVO_CFG);
        let mut ws = AevoWs::new(&config);

        let symbols = vec![Symbol::new(consts::ETH)];
        let order_fun = Box::new(move |order| {
            println!("order: {:?}", order);
        });
        ws.subscribe_order(symbols, order_fun);

        ws.connect().unwrap();
        ws.send_auth().unwrap();
        ws.send_subs().unwrap();
        for i in 0..5 {
            println!("\niteration: {i}");
            if let Err(err) = ws.handle_one_msg() {
                println!("error occurred on websocket connection: {err}");
                break;
            }
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_positions() {
        let config = load_config(consts::AEVO_CFG);
        let mut ws = AevoWs::new(&config);

        let symbols = vec![Symbol::new(consts::ETH)];
        let position_fun = Box::new(move |position| {
            println!("position: {:?}", position);
        });
        ws.subscribe_position(symbols, position_fun);

        ws.connect().unwrap();
        ws.send_auth().unwrap();
        ws.send_subs().unwrap();
        for i in 0..5 {
            println!("\niteration: {i}");
            if let Err(err) = ws.handle_one_msg() {
                println!("error occurred on websocket connection: {err}");
                break;
            }
        }
    }
}
