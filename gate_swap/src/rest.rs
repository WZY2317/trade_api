use super::prelude::*;
use base::rest::*;
use const_str::format as cfmt;
use serde::de::DeserializeOwned;
use sha2::Digest;
use sha2::Sha512;

pub const LIMIT: u32 = 1000;
const API_VERSION: &str = "/api/v4";

const PATH_TIME: &str = "spot/time";
const PATH_ACCOUNT: &str = cfmt!("futures/{SETTLE}/accounts");
const PATH_POSITIONS: &str = cfmt!("futures/{SETTLE}/positions");
const PATH_CONTRACTS: &str = cfmt!("futures/{SETTLE}/contracts");

#[derive(Clone)]
pub struct GateSwapRest {
    base_url: Url,
    client: ureq::Agent,
    is_testnet: bool,
    is_spot: bool,
    pub(crate) key: String,
    pub(crate) secret: String,
    pub(crate) is_unified: bool,
}

impl GateSwapRest {
    pub fn new(ex: Exchange, conf: ExConfig) -> Self {
        let base_url = gate_rest_url(conf.is_testnet, conf.is_colo);
        let is_spot = match ex {
            Exchange::GateSpot => true,
            Exchange::GateSwap => false,
            _ => panic!("{ex} not gate"),
        };
        let client =
            common::agent::new_agent(base_url.host().unwrap().to_string(), conf.proxy.as_deref());
        Self {
            base_url,
            client,
            is_testnet: conf.is_testnet,
            is_spot,
            key: conf.key,
            secret: conf.secret,
            is_unified: conf.is_unified,
        }
    }
    pub(crate) fn req<T: serde::de::DeserializeOwned>(
        &self,
        RestReq {
            method,
            path,
            body,
            query_string,
            required_auth,
        }: RestReq<'_>,
    ) -> Result<T, Error> {
        let mut url = self.base_url.join(path).unwrap();
        if !query_string.is_empty() {
            url.set_query(Some(query_string));
        }
        let mut req = self.client.request_url(method, &url);
        if required_auth {
            let time = common::time().to_string();
            let sign = rest_gen_sign(method, path, query_string, &body, &time, &self.secret);
            req = req
                .set("Timestamp", &time)
                .set("SIGN", &sign)
                .set("KEY", &self.key);
        };

        let (status, resp) = send_req(req, &body)?;

        if !status.is_success() {
            let rsp = body_str(resp)?;
            let reason = generate_reason(status, &rsp);
            return Err(Error::new(&format!(
                "{method} {path} {query_string} {body} {status} {reason:?} {rsp}",
            ))
            .reason(reason));
        }

        let body = body_str(resp)?;
        sonic_rs::from_str(&body)
            .map_err(|err| Error::new(&format!("{method} {path} {query_string} {err} {body}")))
    }

    #[inline]
    fn get_signed<RSP: DeserializeOwned>(
        &self,
        path: &'static str,
        query: &str,
    ) -> Result<RSP, Error> {
        self.req(RestReq {
            path,
            query_string: query,
            ..Default::default()
        })
    }
}

impl Default for GateSwapRest {
    fn default() -> Self {
        Self::new(EXCHANGE, ExConfig::default())
    }
}

/// return a list of sign http header key and value
fn rest_gen_sign(
    method: &str,
    path: &str,
    query_string: &str,
    body: &str,
    time: &str,
    secret: &str,
) -> String {
    use hmac::Mac;

    let mut hasher = Sha512::new();
    hasher.update(body.as_bytes());
    let digest = hasher.finalize();
    let body_hexdigest = format!("{digest:02x}");

    let s = format!("{method}\n{API_VERSION}/{path}\n{query_string}\n{body_hexdigest}\n{time}");
    let mut mac = hmac::Hmac::<Sha512>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(s.as_bytes());
    let digest = mac.finalize().into_bytes();
    format!("{digest:02x}")
}

#[derive(Serialize)]
pub struct TimeRangeReq {
    pub from: Option<u64>,
    pub to: Option<u64>,
    pub limit: Option<u32>,
}

#[derive(Serialize)]
struct ContractReq {
    contract: GateSymbol,
}
impl ContractReq {
    fn new(symbol: Symbol) -> Self {
        Self {
            contract: symbol.into(),
        }
    }
    fn ser(&self) -> String {
        serde_urlencoded::to_string(self).unwrap()
    }
}

impl base::ExchangeBase for GateSwapRest {}

/// Account/Positions relative impl
impl GateSwapRest {
    /// usdt account
    pub fn usdt_account(&self) -> Result<GateAccount, Error> {
        self.get_signed(PATH_ACCOUNT, "")
    }
    /// 统一账户余额
    pub fn unified_account(&self) -> Result<Account, Error> {
        let r: AccountInfo = self.get_signed("unified/accounts", "")?;
        Ok(r.to_account())
    }
    /// 查询vip等级,是否统一账户等信息
    pub fn account_detail(&self) -> Result<AccountDetail, Error> {
        let r: AccountDetail = self.get_signed("account/detail", "")?;
        Ok(r)
    }
    #[allow(dead_code)]
    pub fn is_unified(&self) -> Result<bool, Error> {
        Ok(self.account_detail()?.key.mode == 2)
    }
    fn get_bills(&self, mut req: UserTradeReq) -> Result<Vec<GateIncome>, Error> {
        let limit = req.time_range.limit.unwrap_or(LIMIT) as usize;
        let mut ret = Vec::with_capacity(limit);
        loop {
            let cur_page = self.req::<Vec<GateIncome>>(RestReq {
                path: cfmt!("futures/{SETTLE}/account_book"),
                query_string: &serde_urlencoded::to_string(&req)?,
                ..Default::default()
            })?;
            let cur_len = cur_page.len();
            if cur_len < limit {
                ret.extend(cur_page);
                break;
            }
            let last_timestamp = cur_page.last().unwrap().time.timestamp();

            ret.extend(cur_page);
            // data is order by time desc
            req.time_range.to = Some(last_timestamp as u64);
        }
        Ok(ret.into_iter().map(Into::into).collect())
    }
    pub fn positions_by_symbol(&self, symbol: GateSymbol) -> Result<Vec<GatePosition>, Error> {
        self.req::<Vec<GatePosition>>(RestReq {
            path: &format!("futures/{SETTLE}/dual_comp/positions/{symbol}"),
            ..Default::default()
        })
    }
    pub fn all_positions(&self) -> Result<Vec<GatePosition>, Error> {
        self.req::<Vec<GatePosition>>(RestReq {
            path: PATH_POSITIONS,
            ..Default::default()
        })
    }
    /// 更新双仓模式下的风险限额，可通过查询仓位获取当前交易对仓位的风险限额
    pub fn set_risk_limit(
        &self,
        symbol: GateSymbol,
        risk_limit_notional: Decimal,
    ) -> Result<Vec<GatePosition>, Error> {
        self.req::<Vec<GatePosition>>(RestReq {
            method: "POST",
            path: &format!("futures/{SETTLE}/dual_comp/positions/{symbol}/risk_limit"),
            query_string: &format!("risk_limit={risk_limit_notional}"),
            ..Default::default()
        })
    }

    pub fn get_adls(&self, limit: usize) -> Result<Vec<GateAdlOrder>, Error> {
        self.req::<Vec<GateAdlOrder>>(RestReq {
            method: "GET",
            path: &format!("futures/{SETTLE}/auto_deleverages"),
            query_string: &format!("limit={limit}"),
            ..Default::default()
        })
    }

    pub fn get_liquadates(&self, limit: usize) -> Result<Vec<GateLiqOrder>, Error> {
        self.req::<Vec<GateLiqOrder>>(RestReq {
            method: "GET",
            path: &format!("futures/{SETTLE}/liquidates"),
            query_string: &format!("limit={limit}"),
            ..Default::default()
        })
    }
}

impl base::AccountBase for GateSwapRest {
    fn get_user_id(&self) -> Result<u64, Error> {
        if self.is_testnet {
            return Ok(0);
        }
        Ok(self.account_detail()?.user_id as _)
    }
    /*
    GET /wallet/total_balance 个人账户总额每个钱包的usd估值
    */
    fn get_account(&self) -> Result<Account, Error> {
        if self.is_unified {
            return self.unified_account();
        }
        if self.is_spot {
            let r: Vec<SpotCcy> = self.get_signed("spot/accounts", "")?;
            let mut rsp = Account {
                exchange: Exchange::GateSpot,
                ..Default::default()
            };
            if let Some(x) = r.iter().find(|x| x.currency == USDT) {
                rsp.balance = x.available + x.locked;
                rsp.available_balance = x.available;
                rsp.frozen_balance = x.locked;
            }
            rsp.assets = r
                .into_iter()
                .map(|x| Asset {
                    asset: x.currency,
                    balance: x.available + x.locked,
                    available_balance: x.available,
                    frozen_balance: x.locked,
                    unrealized_pnl: Decimal::ZERO,
                })
                .collect();
            return Ok(rsp);
        }
        Ok(self.usdt_account()?.into())
    }
    fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        let symbol = GateSymbol::from(symbol);
        let is_isolated = match self.positions_by_symbol(symbol.clone()) {
            Ok(x) => {
                if let Some(pos) = x.first() {
                    if pos.leverage() == leverage {
                        return Ok(pos.risk_limit);
                    }
                    pos.is_isolated()
                } else {
                    false
                }
            }
            // 查不到仓位(没有发生交易)，默认是全仓
            Err(_) => false,
        };

        let query = if is_isolated {
            // 逐仓设置杠杠不能传入cross_leverage_limit参数
            format!("leverage={leverage}")
        } else {
            format!("leverage=0&cross_leverage_limit={leverage}")
        };
        let rsp = self.req::<Vec<GatePosition>>(RestReq {
            method: "POST",
            path: &format!("futures/{SETTLE}/dual_comp/positions/{symbol}/leverage"),
            query_string: &query,
            ..Default::default()
        })?;
        Ok(rsp[0].risk_limit)
    }
    fn is_dual_side(&self) -> Result<bool, Error> {
        Ok(self.usdt_account()?.in_dual_mode)
    }
    fn set_dual_side(&self, in_dual_side: bool) -> Result<(), Error> {
        self.req::<GateAccount>(RestReq {
            method: "POST",
            path: cfmt!("futures/{SETTLE}/dual_mode"),
            query_string: &format!("dual_mode={in_dual_side}"),
            ..Default::default()
        })?;
        Ok(())
    }
    fn get_incomes(
        &self,
        begin_ms: u64,
        end_ms: u64,
        symbol: Option<Symbol>,
        income_type: Option<IncomeType>,
    ) -> Result<Vec<Income>, Error> {
        let mut list = self.get_bills(UserTradeReq {
            contract: symbol.map(Into::into),
            order: None,
            offset: 0,
            time_range: TimeRangeReq {
                from: Some(begin_ms / 1000),
                to: Some(end_ms / 1000),
                limit: Some(LIMIT),
            },
            r#type: income_type.map(Into::into),
        })?;
        // sort by time asc
        list.reverse();
        Ok(list.into_iter().map(Into::into).collect())
    }
    fn get_positions_by_symbol(&self, symbol: Symbol) -> Result<Vec<Position>, Error> {
        let pos_list = self.positions_by_symbol(symbol.into())?;
        Ok(pos_list.into_iter().map(Into::into).collect())
    }
    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let pos_list = self.all_positions()?;
        Ok(pos_list.into_iter().map(Into::into).collect())
    }
    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        if self.is_testnet {
            return Ok(CommissionRate {
                symbol,
                maker_commission_rate: rust_decimal_macros::dec!(0.0005),
                taker_commission_rate: rust_decimal_macros::dec!(0.0005),
            });
        }
        #[derive(Deserialize)]
        struct AccountFee {
            futures_maker_fee: Decimal,
            futures_taker_fee: Decimal,
        }

        let fee = self.req::<AccountFee>(RestReq {
            path: "wallet/fee",
            ..Default::default()
        })?;
        Ok(CommissionRate {
            symbol,
            maker_commission_rate: fee.futures_maker_fee,
            taker_commission_rate: fee.futures_taker_fee,
        })
    }
    fn withdraw(&self, withdraw: Withdraw) -> Result<String, Error> {
        let params = WithDrawParams::from(withdraw);
        let body = sonic_rs::to_string(&params)?;
        let rsp: GateWithdrawRsp = self.req(RestReq {
            method: "POST",
            path: "withdrawals",
            body,
            ..Default::default()
        })?;
        log::info!("req={params:?} rsp={rsp:?}");
        Ok(rsp.id)
    }
    fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        let params = TransferParams::from(transfer);
        let body = sonic_rs::to_string(&params)?;
        let _r: RawValue = self.req(RestReq {
            method: "POST",
            path: "wallet/transfers",
            body,
            ..Default::default()
        })?;
        Ok(())
    }
    /// 主账号的账户只使用现货账户
    fn sub_transfer(&self, transfer: SubTransfer) -> Result<(), Error> {
        let params = SubTransferParams::from(transfer);
        let body = sonic_rs::to_string(&params)?;
        let r = self.req::<RawValue>(RestReq {
            method: "POST",
            path: "wallet/sub_account_transfers",
            body,
            ..Default::default()
        });
        if let Err(ref err) = r {
            // HTTP 204 no body
            if err.to_string().contains("EOF") {
                return Ok(());
            }
        }
        r?;
        Ok(())
    }

    fn get_deposit_address(&self, currency: &str, chain: Chain) -> Result<String, Error> {
        let query = format!("currency={currency}", currency = currency,);
        let rsp: DepositAddress = self.req(RestReq {
            path: "wallet/deposit_address",
            query_string: &query,
            ..Default::default()
        })?;

        let gate_chain = GateChain::from(chain);
        let address = rsp
            .multichain_addresses
            .into_iter()
            .find(|x| x.chain == gate_chain)
            .map(|x| x.address)
            .ok_or_else(|| Error::new(&format!("gate {currency} not support {chain:?}",)))?;
        Ok(address)
    }

    fn withdraw_history(&self) -> Result<Vec<DepositWithdrawRecord>, Error> {
        let r: Vec<GtDepositWithdrawItem> = self.req(RestReq {
            path: "/wallet/withdrawals",
            ..Default::default()
        })?;
        Ok(r.into_iter().map(Into::into).collect())
    }

    fn deposit_history(&self) -> Result<Vec<DepositWithdrawRecord>, Error> {
        let r: Vec<GtDepositWithdrawItem> = self.req(RestReq {
            path: "/wallet/deposits",
            ..Default::default()
        })?;
        Ok(r.into_iter().map(Into::into).collect())
    }
}

/// market relative
impl GateSwapRest {
    pub(crate) fn order_book(
        &self,
        symbol: Symbol,
        limit: Option<u32>,
    ) -> Result<OrderBookRest, Error> {
        let query_string = serde_urlencoded::to_string(OrderBookReq {
            contract: symbol.into(),
            with_id: true,
            limit,
        })?;
        self.req::<OrderBookRest>(RestReq {
            path: cfmt!("futures/{SETTLE}/order_book"),
            query_string: &query_string,
            required_auth: false,
            ..Default::default()
        })
    }
    pub fn get_contract(&self, symbol: GateSymbol) -> Result<Contract, Error> {
        self.req(RestReq {
            path: &format!("futures/{SETTLE}/contracts/{symbol}"),
            required_auth: false,
            ..Default::default()
        })
    }
    /// used to build gate symbol->multiplier cache map
    pub fn contracts(&self) -> Result<Vec<Contract>, Error> {
        let r: Vec<Contract> = self.req(RestReq {
            path: PATH_CONTRACTS,
            required_auth: false,
            ..Default::default()
        })?;
        Ok(r.into_iter().filter(|x| x.is_open()).collect())
    }
}

impl base::MarketBase for GateSwapRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn server_time(&self) -> Result<u64, Error> {
        Ok(self
            .req::<ServerTime>(RestReq {
                path: PATH_TIME,
                required_auth: false,
                ..Default::default()
            })?
            .server_time)
    }
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        // 模拟盘ticker价格全为零不可用
        // if self.is_testnet {
        // return Ok(Vec::new());
        // }
        let tickers = self.req::<Vec<GateTicker>>(RestReq {
            path: cfmt!("futures/{SETTLE}/tickers"),
            required_auth: false,
            ..Default::default()
        })?;
        Ok(tickers.into_iter().map(Into::into).collect())
    }
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        let ticker = self.req::<[GateTicker; 1]>(RestReq {
            path: cfmt!("futures/{SETTLE}/tickers"),
            query_string: &ContractReq::new(symbol).ser(),
            required_auth: false,
            ..Default::default()
        })?;
        let [ticker] = ticker;
        Ok(ticker.into())
    }
    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let tickers = self.req::<Vec<GateTicker>>(RestReq {
            path: cfmt!("futures/{SETTLE}/tickers"),
            required_auth: false,
            ..Default::default()
        })?;
        let now = common::time_ms();
        Ok(tickers
            .into_iter()
            .filter(|x| !x.highest_bid.is_zero() && !x.lowest_ask.is_zero())
            .map(|t| t.to_book_ticker(now))
            .collect())
    }
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        let order_book = self.order_book(symbol.clone(), Some(1))?;
        let multiplier = GateSymbol::from(symbol.clone()).multiplier();
        let ask1 = order_book.asks.first().cloned().unwrap_or_default();
        let bid1 = order_book.asks.first().cloned().unwrap_or_default();
        Ok(BookTicker {
            remote_time_ms: (order_book.update * 1000.0) as _,
            local_time_ns: common::time_ns(),
            exchange: EXCHANGE,
            symbol,
            bid_price: bid1.p,
            bid_qty: Decimal::from(bid1.s) * multiplier,
            ask_price: ask1.p,
            ask_qty: Decimal::from(ask1.s) * multiplier,
        })
    }
    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        let orderbook = self.order_book(symbol.clone(), Some(depth))?;
        Ok(orderbook.convert(symbol.into()))
    }
    /// 查询最近1分钟k线，gate会返回两条数据(时间点)，币安返回一条(时间段)
    /// gate 数据去掉第零条就跟币安数据的时间戳对齐了
    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        #[derive(Serialize)]
        struct Req {
            #[serde(flatten)]
            req: TimeRangeReq,
            contract: GateSymbol,
            interval: &'static str,
        }
        let mut req = Req {
            req: TimeRangeReq {
                from: Some(begin_ms / 1000),
                to: Some(end_ms / 1000),
                limit: None,
            },
            contract: symbol.into(),
            interval: "1m",
        };
        let limit = 2000;
        let mut ret = Vec::with_capacity(limit);

        loop {
            let cur_page = self.req::<Vec<GateKline>>(RestReq {
                path: cfmt!("futures/{SETTLE}/candlesticks"),
                query_string: &serde_urlencoded::to_string(&req)?,
                required_auth: false,
                ..Default::default()
            })?;
            let cur_len = cur_page.len();
            if cur_len < limit {
                ret.extend(cur_page);
                break;
            }
            // let last_timestamp = cur_page.iter().map(|x| x.t).max().unwrap();
            let last_timestamp = cur_page.last().unwrap().t;

            ret.extend(cur_page);
            // data is order by time desc
            req.req.from = Some(last_timestamp);

            std::thread::sleep(Duration::from_secs(1));
        }

        ret.remove(0);

        let mul = req.contract.multiplier();
        Ok(ret.into_iter().map(|x| x.convert(mul, 60)).collect())
    }
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let contracts = self.contracts()?;
        Ok(contracts.into_iter().map(Into::into).collect())
    }
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        Ok(self.get_contract(symbol.into())?.into())
    }
    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        Ok(self.contracts()?.into_iter().map(Into::into).collect())
    }
    fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        let v = self.get_contract(symbol.into())?;
        Ok(v.into())
    }
    /// /futures/usdt/risk_limit_tiers?contract=BTC_USDT
    fn max_position_amount(
        &self,
        _leverage: u8,
    ) -> Result<rustc_hash::FxHashMap<Symbol, MaxPosition>, Error> {
        Ok(self
            .contracts()?
            .into_iter()
            .map(|x| (x.name.0.clone(), x.into()))
            .collect())
    }
    fn max_position_amount_by_symbol(
        &self,
        symbol: Symbol,
        leverage: u8,
    ) -> Result<MaxPosition, Error> {
        let path = cfmt!("futures/{SETTLE}/risk_limit_tiers");
        let query_string = ContractReq::new(symbol).ser();
        let mut pos_tiers: Vec<PosTier> = self.get_signed(path, &query_string)?;
        debug_assert!(!pos_tiers.is_empty());
        pos_tiers.sort_unstable_by_key(|x| x.leverage_max);
        let leverage = Decimal::from(leverage);
        let pos_tier = if let Some(x) = pos_tiers.iter().find(|x| x.leverage_max == leverage) {
            x
        } else {
            pos_tiers
                .iter()
                .find(|x| x.leverage_max >= leverage)
                .unwrap_or_else(|| pos_tiers.last().unwrap())
        };
        Ok(MaxPosition {
            max_leverage: pos_tier.leverage_max.floor().try_into().unwrap(),
            max_sz: MaxSz::Notional(pos_tier.risk_limit),
        })
    }
    fn get_multiplier_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
        Ok(self.get_contract(symbol.into())?.quanto_multiplier)
    }
}

impl GateSwapRest {
    pub fn get_open_orders_(&self, symbol: Option<GateSymbol>) -> Result<Vec<GateOrder>, Error> {
        let query_string = if let Some(symbol) = symbol {
            format!("contract={symbol}&status=open")
        } else {
            "status=open".to_string()
        };
        let orders = self.req::<Vec<GateOrder>>(RestReq {
            path: cfmt!("futures/{SETTLE}/orders"),
            query_string: &query_string,
            ..Default::default()
        })?;
        Ok(orders)
    }
    #[allow(dead_code)]
    pub fn get_close_orders_history(
        &self,
        symbol: Option<Symbol>,
    ) -> Result<Vec<CloseOrderHistory>, Error> {
        let query = if let Some(symbol) = symbol {
            format!("contract={}&limit=20", GateSymbol::from(symbol))
        } else {
            "limit=20".to_string()
        };
        self.req(RestReq {
            path: cfmt!("futures/{SETTLE}/position_close"),
            query_string: &query,
            ..Default::default()
        })
    }
    pub(crate) fn user_trades(
        &self,
        symbol: GateSymbol,
        order_id: Option<String>,
        time_range: TimeRangeReq,
    ) -> Result<Vec<UserTrade>, Error> {
        let limit = time_range.limit.unwrap_or(LIMIT) as usize;
        let mut req = UserTradeReq {
            contract: Some(symbol),
            offset: 0,
            order: order_id,
            time_range,
            r#type: None,
        };
        let path = if req.order.is_some() {
            cfmt!("futures/{SETTLE}/my_trades")
        } else {
            cfmt!("futures/{SETTLE}/my_trades_timerange")
        };

        let mut ret = Vec::with_capacity(limit);
        loop {
            let cur = self.req::<Vec<UserTrade>>(RestReq {
                path,
                query_string: &serde_urlencoded::to_string(&req)?,
                ..Default::default()
            })?;
            let cur_len = cur.len();
            ret.extend(cur);
            if cur_len < limit {
                break;
            }
            // data is order by time desc
            req.offset += limit as u32;
        }
        Ok(ret.into_iter().map(Into::into).collect())
    }
}
#[derive(Deserialize)]
pub struct OrderRsp {
    pub id: u64,
}
impl base::OrderBase for GateSwapRest {
    fn get_order_by_id(&self, _symbol: Symbol, order_id: OrderId) -> Result<Order, Error> {
        let path = format!("futures/{SETTLE}/orders/{order_id}");
        let order = self.req::<GateOrder>(RestReq {
            path: &path,
            ..Default::default()
        })?;
        Ok(order.order())
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        let orders = self.get_open_orders_(Some(symbol.into()))?;
        Ok(orders.into_iter().map(|x| x.order()).collect())
    }

    fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        let orders = self.get_open_orders_(None)?;
        Ok(orders.into_iter().map(|x| x.order()).collect())
    }

    /// 下单接口
    fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let gate_order = GateOrderReq::new(
            &order,
            params
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .is_dual_side,
        )?;
        let body = sonic_rs::to_string(&gate_order)?;
        let rsp = self.req::<OrderRsp>(RestReq {
            method: "POST",
            path: cfmt!("futures/{SETTLE}/orders"),
            body,
            ..Default::default()
        })?;
        order.order_id = rsp.id.to_string();
        log::info!("post_order {order:?}");
        Ok(order)
    }

    /// 撤销订单
    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let query_string = ContractReq::new(symbol).ser();
        let _rsp = self.req::<OrderRsp>(RestReq {
            method: "DELETE",
            path: &format!("futures/{SETTLE}/orders/{order_id}"),
            query_string: &query_string,
            ..Default::default()
        })?;
        Ok(())
    }

    /// 修改订单
    fn amend_order(&self, order: &Order) -> Result<(), Error> {
        // FIXME is_dual_side
        let order_req = GateOrderReq::new(order, true)?;
        let req = AmendOrderReq {
            price: Some(order_req.price),
            size: Some(order_req.size),
        };
        let order_id = &order.order_id;
        let body = sonic_rs::to_string(&req)?;
        self.req::<OrderRsp>(RestReq {
            method: "PUT",
            path: &format!("futures/{SETTLE}/orders/{order_id}"),
            body,
            ..Default::default()
        })?;
        Ok(())
    }

    fn get_user_trades(
        &self,
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
        symbol: Symbol,
        order_id: Option<OrderId>,
    ) -> Result<Vec<Trade>, Error> {
        let trades = self.user_trades(
            symbol.into(),
            order_id.map(|x| x.to_string()),
            TimeRangeReq {
                from: begin_ms.map(|x| x / 1000),
                to: end_ms.map(|x| x / 1000),
                limit: None,
            },
        )?;
        Ok(trades.into_iter().map(Into::into).collect())
    }
    // 批量撤销订单
    // 撤销所有订单
}

#[derive(Clone)]
pub struct GateSwapAsyncRest {
    base_url: Url,
    client: Client,
    is_spot: bool,
    pub(crate) key: HeaderValue,
    pub(crate) secret: String,
    pub(crate) is_unified: bool,
}

impl GateSwapAsyncRest {
    pub fn new_spot(conf: ExConfig) -> Self {
        let base_url = gate_rest_url(conf.is_testnet, conf.is_colo);
        Self {
            base_url,
            is_spot: true,
            client: new_async_rest_client(None, conf.proxy.as_deref()),
            key: HeaderValue::from_str(&conf.key).unwrap(),
            secret: conf.secret,
            is_unified: conf.is_unified,
        }
    }

    pub fn new(conf: ExConfig) -> Self {
        let base_url = gate_rest_url(conf.is_testnet, conf.is_colo);
        Self {
            base_url,
            is_spot: false,
            client: new_async_rest_client(None, conf.proxy.as_deref()),
            key: HeaderValue::from_str(&conf.key).unwrap(),
            secret: conf.secret,
            is_unified: conf.is_unified,
        }
    }

    pub(crate) async fn req<RSP: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        query: &str,
        body: &str,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        let mut url = self.base_url.join(path).unwrap();
        if !query.is_empty() {
            url.set_query(Some(query));
        }
        let mut req = self.client.request(method.clone(), url);
        if required_auth {
            let time = common::time().to_string();
            let sign = rest_gen_sign(method.as_str(), path, query, body, &time, &self.secret);
            req = req
                .header("Timestamp", &time)
                .header("SIGN", &sign)
                .header("KEY", &self.key);
        };
        if !body.is_empty() {
            let body = body.to_owned();
            req = req.body(body);
        }

        let rsp = req.send().await?;
        let status = rsp.status();

        if !status.is_success() {
            let rsp = rsp.text().await?;
            let reason = generate_reason(status, &rsp);
            return Err(Error::new(&format!(
                "{method} {path} {query} {body} {status} {reason:?} {rsp}",
            ))
            .reason(reason));
        }

        let rsp = rsp.bytes().await?;
        sonic_rs::from_slice::<RSP>(&rsp).map_err(|err| {
            Error::new(&format!(
                "{method} {path} {query} {err} {}",
                std::str::from_utf8(&rsp).unwrap()
            ))
        })
    }

    #[inline]
    async fn get<RSP: DeserializeOwned>(
        &self,
        path: &'static str,
        query: &str,
    ) -> Result<RSP, Error> {
        self.req(Method::GET, path, query, "", false).await
    }

    #[inline]
    async fn get_signed<RSP: DeserializeOwned>(
        &self,
        path: &str,
        query: &str,
    ) -> Result<RSP, Error> {
        self.req(Method::GET, path, query, "", true).await
    }

    pub async fn usdt_account(&self) -> Result<GateAccount, Error> {
        self.get_signed(PATH_ACCOUNT, "").await
    }
    pub async fn contracts(&self) -> Result<Vec<Contract>, Error> {
        let r: Vec<Contract> = self.get(PATH_CONTRACTS, "").await?;
        Ok(r.into_iter().filter(|x| x.is_open()).collect())
    }

    pub async fn unified_account(&self) -> Result<Account, Error> {
        let r: AccountInfo = self.get_signed("unified/accounts", "").await?;
        Ok(r.to_account())
    }

    pub async fn positions_by_symbol(
        &self,
        symbol: GateSymbol,
    ) -> Result<Vec<GatePosition>, Error> {
        self.get_signed(
            &format!("futures/{SETTLE}/dual_comp/positions/{symbol}"),
            "",
        )
        .await
    }
}

impl AsyncRest for GateSwapAsyncRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    async fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        let symbol = GateSymbol::from(symbol);
        let is_isolated = match self.positions_by_symbol(symbol.clone()).await {
            Ok(x) => {
                if let Some(pos) = x.first() {
                    if pos.leverage() == leverage {
                        return Ok(pos.risk_limit);
                    }
                    pos.is_isolated()
                } else {
                    false
                }
            }
            // 查不到仓位(没有发生交易)，默认是全仓
            Err(_) => false,
        };

        let query = if is_isolated {
            // 逐仓设置杠杠不能传入cross_leverage_limit参数
            format!("leverage={leverage}")
        } else {
            format!("leverage=0&cross_leverage_limit={leverage}")
        };

        let rsp: Vec<GatePosition> = self
            .req(
                Method::POST,
                &format!("futures/{SETTLE}/dual_comp/positions/{symbol}/leverage"),
                &query,
                "",
                true,
            )
            .await?;
        Ok(rsp[0].risk_limit)
    }

    async fn server_time(&self) -> Result<u64, Error> {
        Ok(self.get::<ServerTime>(PATH_TIME, "").await?.server_time)
    }

    async fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let contracts = self.contracts().await?;
        Ok(contracts.into_iter().map(Into::into).collect())
    }

    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        Ok(self
            .contracts()
            .await?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    async fn get_user_id(&self) -> Result<u64, Error> {
        Ok(self.usdt_account().await?.user as _)
    }

    async fn get_account(&self) -> Result<Account, Error> {
        if self.is_unified {
            return self.unified_account().await;
        }
        if self.is_spot {
            let r: Vec<SpotCcy> = self.get_signed("spot/accounts", "").await?;
            let mut rsp = Account {
                exchange: Exchange::GateSpot,
                ..Default::default()
            };
            if let Some(x) = r.iter().find(|x| x.currency == USDT) {
                rsp.balance = x.available + x.locked;
                rsp.available_balance = x.available;
                rsp.frozen_balance = x.locked;
            }
            rsp.assets = r
                .into_iter()
                .map(|x| Asset {
                    asset: x.currency,
                    balance: x.available + x.locked,
                    available_balance: x.available,
                    frozen_balance: x.locked,
                    unrealized_pnl: Decimal::ZERO,
                })
                .collect();
            return Ok(rsp);
        }
        Ok(self.usdt_account().await?.into())
    }

    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let pos_list = self
            .get_signed::<Vec<GatePosition>>(PATH_POSITIONS, "")
            .await?;
        Ok(pos_list.into_iter().map(Into::into).collect())
    }

    async fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let gate_order = GateOrderReq::new(
            &order,
            params
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .is_dual_side,
        )?;
        let body = sonic_rs::to_string(&gate_order)?;
        let rsp: OrderRsp = self
            .req(
                Method::POST,
                cfmt!("futures/{SETTLE}/orders"),
                "",
                &body,
                true,
            )
            .await?;
        order.order_id = rsp.id.to_string();
        log::debug!("post_order {order:?}");
        Ok(order)
    }

    async fn cancel_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        let query_string = ContractReq::new(symbol).ser();
        let _rsp = self
            .req::<OrderRsp>(
                Method::DELETE,
                &format!("futures/{SETTLE}/orders/{order_id}"),
                &query_string,
                "",
                true,
            )
            .await?;
        Ok(())
    }

    async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let tickers = self
            .get::<Vec<GateTicker>>(cfmt!("futures/{SETTLE}/tickers"), "")
            .await?;
        let now = common::time_ms();
        Ok(tickers
            .into_iter()
            .filter(|x| !x.highest_bid.is_zero() && !x.lowest_ask.is_zero())
            .map(|t| t.to_book_ticker(now))
            .collect())
    }
}

fn gate_rest_url(is_testnet: bool, is_colo: bool) -> Url {
    Url::parse(if is_testnet {
        cfmt!("https://fx-api-testnet.gateio.ws{API_VERSION}/")
    } else if is_colo {
        // 需要 aws 账号在 gate colo 白名单且用指定 VPC
        let url = cfmt!("https://apiv4-private.gateapi.io{API_VERSION}/");
        // log::info!("gate rest use colo {url}");
        url
    } else {
        cfmt!("https://api.gateio.ws{API_VERSION}/")
    })
    .unwrap()
}

#[derive(Deserialize)]
struct GateErr {
    label: String,
}

fn generate_reason(status: reqwest::StatusCode, rsp: &str) -> ErrReason {
    let reason = match sonic_rs::from_str::<GateErr>(rsp) {
        Ok(r) => match r.label.as_str() {
            "INSUFFICIENT_AVAILABLE" => ErrReason::BalanceNotEnough,
            "ORDER_NOT_FOUND" => ErrReason::OrderNotFound,
            "ORDER_POC_IMMEDIATE" => ErrReason::MakerOnlyImmediateFill,
            _ => ErrReason::None,
        },
        Err(_err) => {
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                ErrReason::TooManyRequest
            } else {
                ErrReason::None
            }
        }
    };
    reason
}
