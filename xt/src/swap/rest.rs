use crate::base::{self, AccountBase, ExchangeBase, MarketBase, OrderBase};
use crate::swap::model::*;
use common::error::Error;
use hmac::Mac;
use log::warn;
use rust_decimal::Decimal;
use std::str::FromStr;
use url::form_urlencoded;
use url::Url;

const HOST: &str = "https://fapi.xt.com";

pub const EXCHANGE: base::Exchange = base::Exchange::XtSwap;

#[derive(Clone)]
pub struct XtSwapRest {
    host: Url,
    client: ureq::Agent,
    config: base::ExConfig,
}

impl XtSwapRest {
    pub fn new(conf: base::ExConfig) -> Self {
        let host: Url = HOST.parse().unwrap();
        let agent =
            common::agent::new_agent(host.host().unwrap().to_string(), conf.proxy.as_deref());
        Self {
            host,
            client: agent,
            config: conf,
        }
    }

    #[inline]
    fn hex_lower(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "{:02x}", b);
        }
        out
    }

    pub(crate) fn exchange_info(&self) -> Result<Vec<SymbolInfo>, Error> {
        let url = self.host.join("/future/market/v3/public/symbol/list")?;
        let req = self.client.get(url.as_str());
        let resp: XtResp<SymbolListResult> = base::rest::req_get_resp(req, "")?;
        Ok(resp.into_result("xt_symbol_list")?.symbols)
    }

    fn sign_body(&self, path: &str, body: &str, timestamp_ms: u64) -> Result<String, Error> {
        // XT Futures signature rules:
        // unencrypted_string = "validate-appkey=...&validate-timestamp=..."#end_point#request_body
        // signature = HMAC_SHA256_HEX(secret, unencrypted_string)
        // Ref: https://doc.xt.com/docs/futures/Access%20Description/SignatureGeneration
        let fixed_header = format!(
            "validate-appkey={}&validate-timestamp={}",
            self.config.key, timestamp_ms
        );
        // Doc defines: fixed_header#end_point#request_body.
        // In practice, some endpoints send empty body; XT expects *no trailing '#'* when the last part is empty.
        let original = if body.is_empty() {
            format!("{fixed_header}#{path}")
        } else {
            format!("{fixed_header}#{path}#{body}")
        };
        let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(self.config.secret.as_bytes())?;
        mac.update(original.as_bytes());
        let bytes = mac.finalize().into_bytes();
        Ok(Self::hex_lower(bytes.as_slice()))
    }

    fn sign_query(
        &self,
        path: &str,
        query_string: &str,
        timestamp_ms: u64,
    ) -> Result<String, Error> {
        let fixed_header = format!(
            "validate-appkey={}&validate-timestamp={}",
            self.config.key, timestamp_ms
        );
        // Doc defines: fixed_header#end_point#query_string.
        // When query_string is empty, avoid producing a trailing '#'.
        let original = if query_string.is_empty() {
            format!("{fixed_header}#{path}")
        } else {
            format!("{fixed_header}#{path}#{query_string}")
        };
        let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(self.config.secret.as_bytes())?;
        mac.update(original.as_bytes());
        let bytes = mac.finalize().into_bytes();
        Ok(Self::hex_lower(bytes.as_slice()))
    }

    fn build_sorted_query(pairs: Vec<(String, String)>) -> String {
        let mut pairs = pairs
            .into_iter()
            .filter(|(k, v)| !k.is_empty() && !v.is_empty())
            .collect::<Vec<_>>();
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        let mut ser = form_urlencoded::Serializer::new(String::new());
        for (k, v) in pairs {
            ser.append_pair(&k, &v);
        }
        ser.finish()
    }

    fn authed_post_form<T: serde::de::DeserializeOwned>(
        &self,
        path: &'static str,
        pairs: Vec<(String, String)>,
    ) -> Result<T, Error> {
        let body = Self::build_sorted_query(pairs);
        let ts = common::time_ms();
        let sig = self.sign_body(path, &body, ts)?;
        let url = self.host.join(path)?;
        let req = self
            .client
            .post(url.as_str())
            .set("validate-appkey", &self.config.key)
            .set("validate-timestamp", &ts.to_string())
            .set("validate-signature", &sig)
            .set("Content-Type", "application/x-www-form-urlencoded");

        base::rest::req_get_resp::<T>(req, &body)
    }

    fn authed_get<T: serde::de::DeserializeOwned, P: serde::Serialize>(
        &self,
        path: &'static str,
        params: &P,
    ) -> Result<T, Error> {
        // XT requires query keys sorted for signature; serde_urlencoded does not guarantee order.
        let query = serde_urlencoded::to_string(params)?;
        let query = if query.is_empty() {
            query
        } else {
            let pairs = query
                .split('&')
                .filter_map(|kv| kv.split_once('='))
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<Vec<_>>();
            Self::build_sorted_query(pairs)
        };
        let ts = common::time_ms();
        let sig = self.sign_query(path, &query, ts)?;
        if std::env::var("XT_SIGNATURE_DEBUG").unwrap_or_default() == "1" {
            let fixed_header = format!(
                "validate-appkey={}&validate-timestamp={}",
                self.config.key, ts
            );
            let original = if query.is_empty() {
                format!("{fixed_header}#{path}")
            } else {
                format!("{fixed_header}#{path}#{query}")
            };
            eprintln!("[xt signature debug] method=GET path={path}");
            eprintln!("[xt signature debug] query={query}");
            eprintln!("[xt signature debug] unencrypted_string={original}");
            eprintln!("[xt signature debug] validate-signature={sig}");
        }
        let mut url = self.host.join(path)?;
        if !query.is_empty() {
            url.set_query(Some(&query));
        }
        let req = self
            .client
            .get(url.as_str())
            .set("validate-appkey", &self.config.key)
            .set("validate-timestamp", &ts.to_string())
            .set("validate-signature", &sig)
            .set("Content-Type", "application/x-www-form-urlencoded");

        base::rest::req_get_resp::<T>(req, "")
    }

    fn authed_post_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &'static str,
        body: &str,
    ) -> Result<T, Error> {
        let ts = common::time_ms();
        let sig = self.sign_body(path, body, ts)?;
        if std::env::var("XT_SIGNATURE_DEBUG").unwrap_or_default() == "1" {
            let fixed_header = format!(
                "validate-appkey={}&validate-timestamp={}",
                self.config.key, ts
            );
            let original = if body.is_empty() {
                format!("{fixed_header}#{path}")
            } else {
                format!("{fixed_header}#{path}#{body}")
            };
            eprintln!("[xt signature debug] method=POST_JSON path={path}");
            eprintln!("[xt signature debug] body={body}");
            eprintln!("[xt signature debug] unencrypted_string={original}");
            eprintln!("[xt signature debug] validate-signature={sig}");
        }
        let url = self.host.join(path)?;
        let req = self
            .client
            .post(url.as_str())
            .set("validate-appkey", &self.config.key)
            .set("validate-timestamp", &ts.to_string())
            .set("validate-signature", &sig)
            .set("Content-Type", "application/json");

        base::rest::req_get_resp::<T>(req, body)
    }

    fn sanitize_client_order_id(id: &str) -> Option<String> {
        // XT futures rejects some characters (e.g. '_' in "XT_..."), keep strictly alphanumeric.
        let cleaned = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(32)
            .collect::<String>();
        if cleaned.is_empty() {
            None
        } else {
            Some(cleaned)
        }
    }

    fn ensure_client_order_id(order: &mut base::Order) {
        let desired = order
            .custom_order_id
            .clone()
            .unwrap_or_else(|| EXCHANGE.create_client_id(None));
        order.custom_order_id = Self::sanitize_client_order_id(&desired)
            .or_else(|| Self::sanitize_client_order_id(&EXCHANGE.create_client_id(None)));
    }

    fn maybe_apply_position_settings(&self, order: &base::Order, params: &base::PostOrderParams) {
        let symbol = Self::symbol_to_xt(&order.symbol);
        let position_side = Self::pos_side_to_xt(order.position_side).to_string();
        let position_type = if params.is_cross {
            "CROSSED"
        } else {
            "ISOLATED"
        };

        let _ = self
            .authed_post_form::<XtResp<serde_json::Value>>(
                "/future/user/v1/position/change-type",
                vec![
                    ("symbol".to_string(), symbol.clone()),
                    ("positionSide".to_string(), position_side.clone()),
                    ("positionType".to_string(), position_type.to_string()),
                ],
            )
            .and_then(|r| {
                r.into_result("change_position_type")
                    .map(|_| serde_json::Value::Null)
            });

        let _ = self
            .authed_post_form::<XtResp<serde_json::Value>>(
                "/future/user/v1/position/adjust-leverage",
                vec![
                    ("symbol".to_string(), symbol),
                    ("positionSide".to_string(), position_side),
                    ("leverage".to_string(), params.leverage.to_string()),
                ],
            )
            .and_then(|r| {
                r.into_result("adjust_leverage")
                    .map(|_| serde_json::Value::Null)
            });
    }

    fn create_order_pairs(req: &CreateOrderReq) -> Vec<(String, String)> {
        let mut pairs = Vec::<(String, String)>::with_capacity(10);
        if let Some(id) = &req.client_order_id {
            pairs.push(("clientOrderId".to_string(), id.clone()));
        }
        pairs.push(("symbol".to_string(), req.symbol.to_ascii_lowercase()));
        pairs.push(("orderSide".to_string(), req.order_side.clone()));
        pairs.push(("orderType".to_string(), req.order_type.clone()));
        pairs.push(("origQty".to_string(), req.orig_qty.to_string()));
        if let Some(price) = req.price {
            pairs.push(("price".to_string(), price.to_string()));
        }
        if let Some(tif) = &req.time_in_force {
            pairs.push(("timeInForce".to_string(), tif.clone()));
        }
        if let Some(tp) = req.trigger_profit_price {
            pairs.push(("triggerProfitPrice".to_string(), tp.to_string()));
        }
        if let Some(sl) = req.trigger_stop_price {
            pairs.push(("triggerStopPrice".to_string(), sl.to_string()));
        }
        pairs.push(("positionSide".to_string(), req.position_side.clone()));
        pairs
    }

    // NOTE: XT `order/create` doesn't return `orderId`. We intentionally do NOT backfill it here via
    // `order/list` to keep `post_order` minimal (caller can query later if needed).

    fn symbol_to_xt(symbol: &base::Symbol) -> String {
        crate::swap::model::XtSymbol::new(symbol.clone()).to_xt_string()
    }

    fn symbol_from_xt(s: &str) -> base::Symbol {
        crate::swap::model::XtSymbol::from_str(s)
            .map(|x| x.inner)
            .unwrap_or_else(|_| base::Symbol::new(s))
    }

    fn tif_to_xt(tif: base::TimeInForce) -> &'static str {
        match tif {
            base::TimeInForce::GTC => "GTC",
            base::TimeInForce::IOC => "IOC",
            base::TimeInForce::FOK => "FOK",
            base::TimeInForce::MakerOnly => "GTX",
        }
    }

    fn side_to_xt(side: base::Side) -> &'static str {
        match side {
            base::Side::Buy => "BUY",
            base::Side::Sell => "SELL",
        }
    }

    fn pos_side_to_xt(ps: base::PosSide) -> &'static str {
        match ps {
            base::PosSide::Long => "LONG",
            base::PosSide::Short => "SHORT",
        }
    }

    fn order_type_to_xt(typ: base::OrderType) -> &'static str {
        match typ {
            base::OrderType::Limit => "LIMIT",
            base::OrderType::Market => "MARKET",
        }
    }

    #[allow(dead_code)]
    fn trigger_price_type_to_xt(tp: base::TriggerPrice) -> &'static str {
        match tp {
            base::TriggerPrice::MarkPrice(_) => "MARK_PRICE",
            base::TriggerPrice::ContractPrice(_) => "LATEST_PRICE",
        }
    }

    fn order_state_from_xt(s: &str) -> base::OrderState {
        match s {
            "NEW" | "UNFINISHED" => base::OrderState::New,
            "FILLED" => base::OrderState::Filled,
            "CANCELED" | "PARTIALLY_CANCELED" => base::OrderState::Cancelled,
            "REJECTED" | "EXPIRED" | "HISTORY" => base::OrderState::Expired,
            _ => base::OrderState::PendingNew,
        }
    }

    pub(crate) fn markets_from_symbol_infos(items: Vec<SymbolInfo>) -> Vec<base::Market> {
        let mut out = Vec::with_capacity(items.len());
        for s in items {
            if !s.trade_switch || !s.is_open_api {
                continue;
            }
            let contract_size = s.contract_size;
            let tick_size = if s.min_step_price > Decimal::ZERO {
                s.min_step_price
            } else {
                Decimal::new(1, s.price_precision.into())
            };
            let amount_size = Decimal::new(1, s.quantity_precision.into()) * contract_size;
            let symbol = base::Symbol {
                base: s.base_coin.to_ascii_uppercase(),
                quote: s
                    .quote_coin
                    .to_ascii_uppercase()
                    .parse()
                    .unwrap_or(base::QuoteCcy::Other),
            };
            out.push(base::Market {
                exchange: EXCHANGE,
                symbol,
                base_asset: s.base_coin,
                quote_asset: s.quote_coin,
                tick_size,
                amount_size,
                price_precision: s.price_precision,
                amount_precision: s.quantity_precision,
                min_qty: s.min_qty * contract_size,
                max_qty: Decimal::MAX,
                min_notional: s.min_notional,
                max_notional: if s.max_notional.is_zero() {
                    base::Market::MAX_NOTIONAL
                } else {
                    s.max_notional
                },
            });
        }
        out
    }

    pub(crate) fn build_create_order_req(order: &base::Order, orig_qty: i64) -> CreateOrderReq {
        CreateOrderReq {
            client_order_id: order.custom_order_id.clone(),
            symbol: Self::symbol_to_xt(&order.symbol),
            order_side: Self::side_to_xt(order.side).to_string(),
            order_type: Self::order_type_to_xt(order.typ).to_string(),
            orig_qty,
            price: order.price,
            time_in_force: Some(Self::tif_to_xt(order.time_in_force).to_string()),
            // TP/SL not supported for now (keep open/close only).
            trigger_profit_price: None,
            trigger_stop_price: None,
            position_side: Self::pos_side_to_xt(order.position_side).to_string(),
        }
    }

    // TP/SL update helpers removed for now.
}

impl ExchangeBase for XtSwapRest {}

impl AccountBase for XtSwapRest {
    fn get_user_id(&self) -> Result<u64, Error> {
        let resp: XtResp<serde_json::Value> =
            self.authed_get("/future/user/v1/account/info", &())?;
        let v = resp.into_result("get_user_id")?;
        let user_id = v.get("userId").and_then(|x| x.as_u64()).unwrap_or_default();
        Ok(user_id)
    }

    fn get_account(&self) -> Result<base::Account, Error> {
        let resp: XtResp<Vec<BalanceItem>> =
            self.authed_get("/future/user/v1/compat/balance/list", &())?;
        let items = resp.into_result("get_account")?;
        let mut acc = base::Account {
            exchange: EXCHANGE,
            ..Default::default()
        };
        for it in items {
            if it.coin.eq_ignore_ascii_case(base::USDT) {
                acc.balance = it.wallet_balance;
                acc.available_balance = it.available_balance;
                acc.frozen_balance = it.open_order_margin_frozen + it.isolated_margin;
                acc.margin_balance = it.wallet_balance;
                acc.max_withdraw = it.available_balance;
                acc.unrealized_pnl = it.not_profit;
            }
        }
        Ok(acc)
    }

    fn get_positions(&self) -> Result<Vec<base::Position>, Error> {
        let resp: XtResp<Vec<PositionItem>> =
            self.authed_get("/future/user/v1/position/list", &())?;
        let items = resp.into_result("get_positions")?;

        // 拉取行情 ticker 用于计算未实现盈亏（XT position/list 不返回 markPrice）
        let tickers: rustc_hash::FxHashMap<base::Symbol, Decimal> = self
            .get_tickers()
            .map(|ts| ts.into_iter().map(|t| (t.symbol, t.last_price)).collect())
            .unwrap_or_default();

        Ok(items
            .into_iter()
            .filter_map(|p| {
                if p.position_size.is_zero() {
                    return None;
                }
                let symbol = Self::symbol_from_xt(&p.symbol);
                let position_side = if p.position_side == "LONG" {
                    base::PosSide::Long
                } else {
                    base::PosSide::Short
                };

                let pos_amt = p.position_size.abs();
                let mark_price = tickers.get(&symbol).copied().unwrap_or(Decimal::ZERO);
                let unrealized_profit = if p.position_side == "LONG" {
                    (mark_price - p.entry_price) * pos_amt
                } else {
                    (p.entry_price - mark_price) * pos_amt
                };

                Some(base::Position {
                    exchange: EXCHANGE,
                    symbol,
                    position_side,
                    leverage: p.leverage,
                    entry_price: p.entry_price,
                    position_amt: pos_amt,
                    unrealized_profit,
                    mark_price,
                    liq_price: if p.liquidation_price.is_zero() {
                        None
                    } else {
                        Some(p.liquidation_price)
                    },
                    isolated: p.position_type == "ISOLATED",
                    initial_margin: p.isolated_margin,
                    ..Default::default()
                })
            })
            .collect())
    }
}

impl MarketBase for XtSwapRest {
    fn exchange(&self) -> base::Exchange {
        EXCHANGE
    }

    fn server_time(&self) -> Result<u64, Error> {
        #[derive(serde::Deserialize)]
        struct TickerItem {
            #[serde(rename = "t")]
            t: u64,
        }
        let url = self.host.join("/future/market/v1/public/q/tickers")?;
        let req = self.client.get(url.as_str());
        let resp: XtResp<Vec<TickerItem>> = base::rest::req_get_resp(req, "")?;
        let items = resp.into_result("server_time")?;
        Ok(items.first().map(|x| x.t).unwrap_or_else(common::time_ms))
    }

    fn get_tickers(&self) -> Result<Vec<base::Ticker>, Error> {
        #[derive(serde::Deserialize)]
        struct XtTickerItem {
            #[serde(rename = "t")]
            t: u64,
            #[serde(rename = "s")]
            s: String,
            #[serde(
                rename = "c",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            c: Decimal,
            #[serde(
                rename = "h",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            h: Decimal,
            #[serde(
                rename = "l",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            l: Decimal,
            #[serde(
                rename = "o",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            o: Decimal,
            #[serde(
                rename = "a",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            a: Decimal,
            #[serde(
                rename = "v",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            v: Decimal,
            #[serde(
                rename = "r",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            r: Decimal,
        }
        let url = self.host.join("/future/market/v1/public/q/tickers")?;
        let req = self.client.get(url.as_str());
        let resp: XtResp<Vec<XtTickerItem>> = base::rest::req_get_resp(req, "")?;
        let items = resp.into_result("get_tickers")?;
        Ok(items
            .into_iter()
            .map(|it| {
                let sym = Self::symbol_from_xt(&it.s);
                let price_change = it.c - it.o;
                base::Ticker {
                    symbol: sym,
                    end_time: it.t,
                    high_price: it.h,
                    low_price: it.l,
                    open_price: it.o,
                    last_price: it.c,
                    volume: it.a,
                    quote_volume: it.v,
                    price_change,
                    price_change_percent: it.r,
                }
            })
            .collect())
    }

    fn get_ticker_by_symbol(&self, symbol: base::Symbol) -> Result<base::Ticker, Error> {
        #[derive(serde::Deserialize)]
        struct XtTicker {
            #[serde(rename = "t")]
            t: u64,
            #[serde(rename = "s")]
            _s: String,
            #[serde(
                rename = "c",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            c: Decimal,
            #[serde(
                rename = "h",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            h: Decimal,
            #[serde(
                rename = "l",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            l: Decimal,
            #[serde(
                rename = "o",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            o: Decimal,
            #[serde(
                rename = "a",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            a: Decimal,
            #[serde(
                rename = "v",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            v: Decimal,
            #[serde(
                rename = "r",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            r: Decimal,
        }
        let sym = Self::symbol_to_xt(&symbol);
        let url = self.host.join("/future/market/v1/public/q/ticker")?;
        let url = Url::parse_with_params(url.as_str(), &[("symbol", sym.as_str())])?;
        let req = self.client.get(url.as_str());
        let resp: XtResp<XtTicker> = base::rest::req_get_resp(req, "")?;
        let it = resp.into_result("get_ticker_by_symbol")?;
        let price_change = it.c - it.o;
        Ok(base::Ticker {
            symbol,
            end_time: it.t,
            high_price: it.h,
            low_price: it.l,
            open_price: it.o,
            last_price: it.c,
            volume: it.a,
            quote_volume: it.v,
            price_change,
            price_change_percent: it.r,
        })
    }

    fn get_order_book(&self, symbol: base::Symbol, depth: u32) -> Result<base::OrderBook, Error> {
        #[derive(serde::Deserialize)]
        struct DepthResult {
            #[serde(rename = "t")]
            t: u64,
            #[serde(rename = "s")]
            _s: String,
            #[serde(rename = "b")]
            bids: Vec<(String, String)>,
            #[serde(rename = "a")]
            asks: Vec<(String, String)>,
        }
        let sym = Self::symbol_to_xt(&symbol);
        let level = depth.to_string();
        let url = self.host.join("/future/market/v1/public/q/depth")?;
        let url = Url::parse_with_params(
            url.as_str(),
            &[("symbol", sym.as_str()), ("level", level.as_str())],
        )?;
        let req = self.client.get(url.as_str());
        let resp: XtResp<DepthResult> = base::rest::req_get_resp(req, "")?;
        let d = resp.into_result("get_order_book")?;

        let prefix_mul = crate::swap::model::SWAP_SYMBOL_TO_PREFIX_MUL
            .get(&symbol.base)
            .copied()
            .unwrap_or(1);
        let asks = d
            .asks
            .into_iter()
            .filter_map(|(p, q)| Some((p.parse().ok()?, q.parse().ok()?)))
            .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
            .collect::<Vec<_>>();
        let bids = d
            .bids
            .into_iter()
            .filter_map(|(p, q)| Some((p.parse().ok()?, q.parse().ok()?)))
            .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
            .collect::<Vec<_>>();

        Ok(base::OrderBook {
            exchange: EXCHANGE,
            symbol,
            time_ms: d.t,
            asks,
            bids,
        })
    }

    fn get_book_ticker_by_symbol(&self, symbol: base::Symbol) -> Result<base::BookTicker, Error> {
        let ob = self.get_order_book(symbol.clone(), 5)?;
        let ((ask_price, ask_qty), (bid_price, bid_qty)) = ob.book_ticker();
        Ok(base::BookTicker {
            exchange: EXCHANGE,
            symbol,
            bid_price,
            bid_qty,
            ask_price,
            ask_qty,
            remote_time_ms: ob.time_ms,
            local_time_ns: 0,
        })
    }

    fn get_book_tickers(&self) -> Result<Vec<base::BookTicker>, Error> {
        let markets = self.get_markets()?;
        let mut out = Vec::with_capacity(markets.len());
        for m in markets {
            if let Ok(bt) = self.get_book_ticker_by_symbol(m.symbol) {
                out.push(bt);
            }
        }
        Ok(out)
    }

    fn get_markets(&self) -> Result<Vec<base::Market>, Error> {
        let url = self.host.join("/future/market/v3/public/symbol/list")?;
        let req = self.client.get(url.as_str());
        let resp: XtResp<SymbolListResult> = base::rest::req_get_resp(req, "")?;
        let items = resp.into_result("get_markets")?.symbols;

        let mut out = Vec::with_capacity(items.len());
        for s in items {
            if !s.trade_switch || !s.is_open_api {
                continue;
            }
            let contract_size = s.contract_size;
            // quantityPrecision/pricePrecision are decimals digits; minStepPrice gives concrete tick size.
            let tick_size = if s.min_step_price > Decimal::ZERO {
                s.min_step_price
            } else {
                Decimal::new(1, s.price_precision.into())
            };
            let amount_size = Decimal::new(1, s.quantity_precision.into()) * contract_size;
            let symbol = base::Symbol {
                base: s.base_coin.to_ascii_uppercase(),
                quote: s
                    .quote_coin
                    .to_ascii_uppercase()
                    .parse()
                    .unwrap_or(base::QuoteCcy::Other),
            };

            out.push(base::Market {
                exchange: EXCHANGE,
                symbol,
                base_asset: s.base_coin,
                quote_asset: s.quote_coin,
                tick_size,
                amount_size,
                price_precision: s.price_precision,
                amount_precision: s.quantity_precision,
                min_qty: s.min_qty * contract_size,
                max_qty: Decimal::MAX,
                min_notional: s.min_notional,
                max_notional: if s.max_notional.is_zero() {
                    base::Market::MAX_NOTIONAL
                } else {
                    s.max_notional
                },
            });
        }
        Ok(out)
    }

    fn get_market_by_symbol(&self, symbol: base::Symbol) -> Result<base::Market, Error> {
        let markets = self.get_markets()?;
        markets
            .into_iter()
            .find(|m| m.symbol == symbol)
            .ok_or_else(|| Error::new("xt market not found"))
    }

    fn get_funding_by_symbol(&self, symbol: base::Symbol) -> Result<base::Funding, Error> {
        #[derive(serde::Deserialize)]
        struct FundingRate {
            #[serde(
                rename = "fundingRate",
                deserialize_with = "common::serde_aux::de_from_num_or_str"
            )]
            funding_rate: Decimal,
            #[serde(rename = "nextCollectionTime")]
            next_collection_time: u64,
            #[serde(rename = "collectionInternal")]
            collection_internal: u8,
        }
        let sym = Self::symbol_to_xt(&symbol);
        let url = self.host.join("/future/market/v1/public/q/funding-rate")?;
        let url = Url::parse_with_params(url.as_str(), &[("symbol", sym.as_str())])?;
        let req = self.client.get(url.as_str());
        let resp: XtResp<FundingRate> = base::rest::req_get_resp(req, "")?;
        let fr = resp.into_result("get_funding_by_symbol")?;
        let next_funding_at =
            chrono::DateTime::from_timestamp_millis(fr.next_collection_time as i64)
                .unwrap_or_else(chrono::Utc::now)
                .naive_utc();
        Ok(base::Funding {
            exchange: EXCHANGE,
            symbol,
            funding_rate: fr.funding_rate,
            next_funding_at,
            funding_interval_hours: fr.collection_internal,
            next_funding_predict: None,
        })
    }

    fn get_fundings(&self) -> Result<Vec<base::Funding>, Error> {
        let url = self.host.join("/future/market/v1/public/q/funding-rates")?;
        let req = self.client.get(url.as_str());
        let resp: XtResp<std::collections::BTreeMap<String, String>> =
            base::rest::req_get_resp(req, "")?;
        let m = resp.into_result("get_fundings")?;

        let now = chrono::Utc::now().naive_utc();
        let mut out = Vec::with_capacity(m.len());
        for (sym, v) in m {
            let (rate_s, interval_s) = v.split_once(',').unwrap_or((v.as_str(), "8"));
            let funding_rate: Decimal = rate_s.parse().unwrap_or(Decimal::ZERO);
            let interval: u8 = interval_s.parse().unwrap_or(8);
            let symbol = Self::symbol_from_xt(&sym);
            out.push(base::Funding {
                exchange: EXCHANGE,
                symbol,
                funding_rate,
                next_funding_at: now + chrono::Duration::hours(interval as i64),
                funding_interval_hours: interval,
                next_funding_predict: None,
            });
        }
        Ok(out)
    }

    fn get_multiplier_by_symbol(&self, symbol: base::Symbol) -> Result<Decimal, Error> {
        let sym = Self::symbol_to_xt(&symbol);
        let url = self.host.join("/future/market/v3/public/symbol/list")?;
        let req = self.client.get(url.as_str());
        let resp: XtResp<SymbolListResult> = base::rest::req_get_resp(req, "")?;
        let items = resp.into_result("get_multiplier_by_symbol")?.symbols;
        for s in items {
            if s.symbol == sym {
                return Ok(s.contract_size);
            }
        }
        Err(Error::new("xt multiplier not found"))
    }
}

impl OrderBase for XtSwapRest {
    fn get_open_orders(&self) -> Result<Vec<base::Order>, Error> {
        let resp: XtResp<Vec<OpenOrderItem>> =
            self.authed_post_form("/future/trade/v1/order/list-open-order", vec![])?;
        let items = resp.into_result("get_open_orders")?;
        Ok(items
            .into_iter()
            .map(|it| {
                let symbol = Self::symbol_from_xt(&it.symbol);
                base::Order {
                    exchange: EXCHANGE,
                    symbol: symbol.clone(),
                    side: if it.order_side == "BUY" {
                        base::Side::Buy
                    } else {
                        base::Side::Sell
                    },
                    typ: if it.order_type == "LIMIT" {
                        base::OrderType::Limit
                    } else {
                        base::OrderType::Market
                    },
                    time_in_force: match it.time_in_force.as_str() {
                        "IOC" => base::TimeInForce::IOC,
                        "FOK" => base::TimeInForce::FOK,
                        "GTX" => base::TimeInForce::MakerOnly,
                        _ => base::TimeInForce::GTC,
                    },
                    order_id: it.order_id,
                    custom_order_id: it.client_order_id.filter(|s| !s.is_empty()),
                    amount: it.orig_qty * crate::swap::model::contract_size_by_base(&symbol.base),
                    filled_amount: it.executed_qty
                        * crate::swap::model::contract_size_by_base(&symbol.base),
                    avg_price: it.avg_price,
                    price: Some(it.price),
                    state: Self::order_state_from_xt(&it.state),
                    ..Default::default()
                }
            })
            .collect())
    }
    fn get_order_by_id(
        &self,
        _symbol: base::Symbol,
        order_id: base::OrderId,
    ) -> Result<base::Order, Error> {
        let resp: XtResp<OrderDetail> = self.authed_get(
            "/future/trade/v1/order/detail",
            &OrderDetailReq { order_id },
        )?;
        let item = resp.into_result("get_order_by_id")?;

        let symbol = base::Symbol {
            base: item
                .symbol
                .split('_')
                .next()
                .unwrap_or("")
                .to_ascii_uppercase(),
            quote: base::QuoteCcy::USDT,
        };
        let cs = crate::swap::model::contract_size_by_base(&symbol.base);

        Ok(base::Order {
            exchange: EXCHANGE,
            symbol,
            side: if item.order_side == "BUY" {
                base::Side::Buy
            } else {
                base::Side::Sell
            },
            typ: if item.order_type == "LIMIT" {
                base::OrderType::Limit
            } else {
                base::OrderType::Market
            },
            time_in_force: match item.time_in_force.as_str() {
                "IOC" => base::TimeInForce::IOC,
                "FOK" => base::TimeInForce::FOK,
                "GTX" => base::TimeInForce::MakerOnly,
                _ => base::TimeInForce::GTC,
            },
            order_id: item.order_id.to_string(),
            custom_order_id: if item.client_order_id.is_empty() {
                None
            } else {
                Some(item.client_order_id)
            },
            // XT returns contracts; convert back to qty.
            amount: Decimal::from(item.orig_qty) * cs,
            filled_amount: Decimal::from(item.executed_qty) * cs,
            avg_price: item.avg_price,
            price: Some(item.price),
            state: Self::order_state_from_xt(&item.state),
            ..Default::default()
        })
    }

    fn get_open_orders_by_symbol(&self, symbol: base::Symbol) -> Result<Vec<base::Order>, Error> {
        let sym = Self::symbol_to_xt(&symbol);
        let resp: XtResp<Vec<OpenOrderItem>> = self.authed_post_form(
            "/future/trade/v1/order/list-open-order",
            vec![("symbol".to_string(), sym)],
        )?;
        let items = resp.into_result("get_open_orders_by_symbol")?;
        Ok(items
            .into_iter()
            .map(|it| base::Order {
                // XT returns contracts; convert back to qty.
                exchange: EXCHANGE,
                symbol: symbol.clone(),
                side: if it.order_side == "BUY" {
                    base::Side::Buy
                } else {
                    base::Side::Sell
                },
                typ: if it.order_type == "LIMIT" {
                    base::OrderType::Limit
                } else {
                    base::OrderType::Market
                },
                time_in_force: match it.time_in_force.as_str() {
                    "IOC" => base::TimeInForce::IOC,
                    "FOK" => base::TimeInForce::FOK,
                    "GTX" => base::TimeInForce::MakerOnly,
                    _ => base::TimeInForce::GTC,
                },
                order_id: it.order_id,
                custom_order_id: it.client_order_id.filter(|s| !s.is_empty()),
                amount: it.orig_qty * crate::swap::model::contract_size_by_base(&symbol.base),
                filled_amount: it.executed_qty
                    * crate::swap::model::contract_size_by_base(&symbol.base),
                avg_price: it.avg_price,
                price: Some(it.price),
                state: Self::order_state_from_xt(&it.state),
                ..Default::default()
            })
            .collect())
    }

    fn cancel_order(&self, _symbol: base::Symbol, order_id: base::OrderId) -> Result<(), Error> {
        let resp: XtResp<serde_json::Value> = self.authed_post_form(
            "/future/trade/v1/order/cancel",
            vec![("orderId".to_string(), order_id.to_string())],
        )?;
        let _ = resp.into_result("cancel_order")?;
        Ok(())
    }

    fn amend_order(&self, order: &base::Order) -> Result<(), Error> {
        if order.order_id.is_empty() {
            return Err(Error::new("xt amend_order requires order_id"));
        }
        let price = order
            .price
            .ok_or_else(|| Error::new("xt amend_order requires price"))?;
        let orig_qty = crate::swap::model::qty_to_contracts_exact(&order.symbol.base, order.amount)
            .map_err(|e| Error::new(&e.to_string()))?;

        let req = UpdateOrderReq {
            order_id: order.order_id.clone(),
            price,
            orig_qty,
            trigger_profit_price: None,
            trigger_stop_price: None,
            trigger_price_type: None,
            profit_delegate_order_type: None,
            profit_delegate_time_in_force: None,
            profit_delegate_price: None,
            stop_delegate_order_type: None,
            stop_delegate_time_in_force: None,
            stop_delegate_price: None,
        };
        let body = serde_json::to_string(&req).map_err(|e| Error::new(&e.to_string()))?;
        let resp: XtResp<serde_json::Value> =
            self.authed_post_json("/future/trade/v1/order/update", &body)?;
        let _ = resp.into_result("amend_order")?;
        Ok(())
    }

    fn post_order(
        &self,
        mut order: base::Order,
        _params: Option<base::PostOrderParams>,
    ) -> Result<base::Order, Error> {
        if order.exchange != EXCHANGE && order.exchange != base::Exchange::default() {
            // allow callers that didn't fill exchange yet
            order.exchange = EXCHANGE;
        }

        if let Some(params) = _params.as_ref() {
            self.maybe_apply_position_settings(&order, params);
        }
        Self::ensure_client_order_id(&mut order);

        let orig_qty = crate::swap::model::qty_to_contracts_exact(&order.symbol.base, order.amount)
            .map_err(|e| Error::new(&e.to_string()))?;

        if order.typ == base::OrderType::Limit && order.price.is_none() {
            return Err(Error::new("xt futures limit order requires price"));
        }

        let req = Self::build_create_order_req(&order, orig_qty);
        let pairs = Self::create_order_pairs(&req);
        let resp: XtResp<serde_json::Value> =
            self.authed_post_form("/future/trade/v1/order/create", pairs)?;
        let _ = resp.into_result("post_order")?;

        Ok(order)
    }
}

// ------------------- async -------------------

#[derive(Clone)]
pub struct XtSwapAsyncRest {
    host: Url,
    client: base::rest::Client,
    config: base::ExConfig,
}

impl XtSwapAsyncRest {
    pub fn new(conf: base::ExConfig) -> Self {
        let host: Url = HOST.parse().unwrap();
        Self {
            host,
            client: base::rest::new_async_rest_client(None, conf.proxy.as_deref()),
            config: conf,
        }
    }

    fn sign_body(&self, path: &str, body: &str, timestamp_ms: u64) -> Result<String, Error> {
        let fixed_header = format!(
            "validate-appkey={}&validate-timestamp={}",
            self.config.key, timestamp_ms
        );
        let original = if body.is_empty() {
            format!("{fixed_header}#{path}")
        } else {
            format!("{fixed_header}#{path}#{body}")
        };
        let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(self.config.secret.as_bytes())?;
        mac.update(original.as_bytes());
        let bytes = mac.finalize().into_bytes();
        Ok(XtSwapRest::hex_lower(bytes.as_slice()))
    }

    fn sign_query(
        &self,
        path: &str,
        query_string: &str,
        timestamp_ms: u64,
    ) -> Result<String, Error> {
        let fixed_header = format!(
            "validate-appkey={}&validate-timestamp={}",
            self.config.key, timestamp_ms
        );
        let original = if query_string.is_empty() {
            format!("{fixed_header}#{path}")
        } else {
            format!("{fixed_header}#{path}#{query_string}")
        };
        let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(self.config.secret.as_bytes())?;
        mac.update(original.as_bytes());
        let bytes = mac.finalize().into_bytes();
        Ok(XtSwapRest::hex_lower(bytes.as_slice()))
    }

    /// Async version of `XtSwapRest::maybe_apply_position_settings`.
    async fn apply_position_settings_async(
        &self,
        order: &base::Order,
        params: &base::PostOrderParams,
    ) {
        let symbol = XtSwapRest::symbol_to_xt(&order.symbol);
        let position_side = XtSwapRest::pos_side_to_xt(order.position_side).to_string();
        let position_type = if params.is_cross {
            "CROSSED"
        } else {
            "ISOLATED"
        };

        // change position type (CROSSED / ISOLATED)
        let change_pairs = vec![
            ("symbol".to_string(), symbol.clone()),
            ("positionSide".to_string(), position_side.clone()),
            ("positionType".to_string(), position_type.to_string()),
        ];
        let _ = self
            .authed_post_form_async("/future/user/v1/position/change-type", change_pairs)
            .await
            .map(|r| r.into_result("change_position_type").ok());

        // adjust leverage
        let leverage_pairs = vec![
            ("symbol".to_string(), symbol),
            ("positionSide".to_string(), position_side),
            ("leverage".to_string(), params.leverage.to_string()),
        ];
        let _ = self
            .authed_post_form_async("/future/user/v1/position/adjust-leverage", leverage_pairs)
            .await
            .map(|r| r.into_result("adjust_leverage").ok());
    }

    async fn authed_post_form_async(
        &self,
        path: &'static str,
        pairs: Vec<(String, String)>,
    ) -> Result<XtResp<serde_json::Value>, Error> {
        let body = XtSwapRest::build_sorted_query(pairs);
        let ts = common::time_ms();
        let sig = self.sign_body(path, &body, ts)?;
        let url = self.host.join(path)?;
        let rsp = self
            .client
            .request(base::rest::Method::POST, url)
            .header("validate-appkey", &self.config.key)
            .header("validate-timestamp", ts)
            .header("validate-signature", sig)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await?;
        let status = rsp.status();
        let bytes = rsp.bytes().await?;
        if !status.is_success() {
            let resp_body = std::str::from_utf8(&bytes).unwrap_or("(non-utf8)");
            warn!(
                "XT_APPLY_SETTINGS_ERROR status={} path={} response_body={}",
                status, path, resp_body,
            );
            return Err(Error::new(resp_body));
        }
        sonic_rs::from_slice(&bytes).map_err(|e| Error::new(&e.to_string()))
    }

    async fn authed_get<T: serde::de::DeserializeOwned, P: serde::Serialize>(
        &self,
        path: &'static str,
        params: &P,
    ) -> Result<T, Error> {
        let query = serde_urlencoded::to_string(params)?;
        let query = if query.is_empty() {
            query
        } else {
            let pairs = query
                .split('&')
                .filter_map(|kv| kv.split_once('='))
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<Vec<_>>();
            XtSwapRest::build_sorted_query(pairs)
        };
        let ts = common::time_ms();
        let sig = self.sign_query(path, &query, ts)?;
        let mut url = self.host.join(path)?;
        if !query.is_empty() {
            url.set_query(Some(&query));
        }
        let rsp = self
            .client
            .request(base::rest::Method::GET, url)
            .header("validate-appkey", &self.config.key)
            .header("validate-timestamp", ts)
            .header("validate-signature", sig)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .send()
            .await?;
        let status = rsp.status();
        let bytes = rsp.bytes().await?;
        if !status.is_success() {
            return Err(Error::new(
                std::str::from_utf8(&bytes).unwrap_or("xt http error"),
            ));
        }
        sonic_rs::from_slice(&bytes).map_err(|e| Error::new(&e.to_string()))
    }

    #[allow(dead_code)]
    async fn authed_post_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &'static str,
        body: &str,
    ) -> Result<T, Error> {
        let ts = common::time_ms();
        let sig = self.sign_body(path, body, ts)?;
        let url = self.host.join(path)?;
        let rsp = self
            .client
            .request(base::rest::Method::POST, url)
            .header("validate-appkey", &self.config.key)
            .header("validate-timestamp", ts)
            .header("validate-signature", sig)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await?;
        let status = rsp.status();
        let bytes = rsp.bytes().await?;
        if !status.is_success() {
            return Err(Error::new(
                std::str::from_utf8(&bytes).unwrap_or("xt http error"),
            ));
        }
        sonic_rs::from_slice(&bytes).map_err(|e| Error::new(&e.to_string()))
    }
    async fn req<T: serde::de::DeserializeOwned>(
        &self,
        method: base::rest::Method,
        path: &'static str,
        body: &str,
        required_auth: bool,
    ) -> Result<T, Error> {
        let url = self.host.join(path)?;
        let _method_dbg = format!("{method:?}");
        let mut req = self.client.request(method, url);
        if required_auth {
            let ts = common::time_ms();
            let sig = self.sign_body(path, body, ts)?;
            req = req
                .header("validate-appkey", &self.config.key)
                .header("validate-timestamp", ts)
                .header("validate-signature", sig)
                .header("Content-Type", "application/json");
        }
        let req = if body.is_empty() {
            req
        } else {
            req.body(body.to_string())
        };
        let rsp = req.send().await?;
        let status = rsp.status();
        let bytes = rsp.bytes().await?;
        if !status.is_success() {
            let resp_body = std::str::from_utf8(&bytes).unwrap_or("(non-utf8)");
            log::warn!(
                "XT_HTTP_ERROR status={} path={} request_body={} response_body={}",
                status,
                path,
                body,
                resp_body,
            );
            return Err(Error::new(resp_body));
        }
        sonic_rs::from_slice(&bytes).map_err(|e| Error::new(&e.to_string()))
    }
    async fn authed_post_form<T: serde::de::DeserializeOwned>(
        &self,
        path: &'static str,
        pairs: Vec<(String, String)>,
    ) -> Result<T, Error> {
        let body = XtSwapRest::build_sorted_query(pairs);
        let ts = common::time_ms();
        let sig = self.sign_body(path, &body, ts)?;
        let url = self.host.join(path)?;
        let rsp = self
            .client
            .request(base::rest::Method::POST, url)
            .header("validate-appkey", &self.config.key)
            .header("validate-timestamp", ts)
            .header("validate-signature", sig)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await?;
        let status = rsp.status();
        let bytes = rsp.bytes().await?;
        if !status.is_success() {
            return Err(Error::new(
                std::str::from_utf8(&bytes).unwrap_or("xt http error"),
            ));
        }
        sonic_rs::from_slice(&bytes).map_err(|e| Error::new(&e.to_string()))
    }
}

impl base::rest::AsyncRest for XtSwapAsyncRest {
    fn exchange(&self) -> base::Exchange {
        EXCHANGE
    }

    async fn get_markets(&self) -> Result<Vec<base::Market>, Error> {
        let url = self.host.join("/future/market/v3/public/symbol/list")?;
        let rsp = self.client.get(url).send().await?;
        let status = rsp.status();
        let bytes = rsp.bytes().await?;
        if !status.is_success() {
            return Err(Error::new(
                std::str::from_utf8(&bytes).unwrap_or("xt http error"),
            ));
        }
        let resp: XtResp<SymbolListResult> = sonic_rs::from_slice(&bytes)?;
        let items = resp.into_result("get_markets")?.symbols;

        let mut out = Vec::with_capacity(items.len());
        for s in items {
            if !s.trade_switch || !s.is_open_api {
                continue;
            }

            let contract_size = s.contract_size;

            let tick_size = if s.min_step_price > Decimal::ZERO {
                s.min_step_price
            } else {
                Decimal::new(1, s.price_precision.into())
            };
            let amount_size = Decimal::new(1, s.quantity_precision.into()) * contract_size;
            let symbol = base::Symbol {
                base: s.base_coin.to_ascii_uppercase(),
                quote: s
                    .quote_coin
                    .to_ascii_uppercase()
                    .parse()
                    .unwrap_or(base::QuoteCcy::Other),
            };

            out.push(base::Market {
                exchange: EXCHANGE,
                symbol,
                base_asset: s.base_coin,
                quote_asset: s.quote_coin,
                tick_size,
                amount_size,
                price_precision: s.price_precision,
                amount_precision: s.quantity_precision,
                min_qty: s.min_qty * contract_size,
                max_qty: Decimal::MAX,
                min_notional: s.min_notional,
                max_notional: if s.max_notional.is_zero() {
                    base::Market::MAX_NOTIONAL
                } else {
                    s.max_notional
                },
            });
        }
        Ok(out)
    }

    async fn server_time(&self) -> Result<u64, Error> {
        // The futures ticker endpoints include a server timestamp field "t".
        #[derive(serde::Deserialize)]
        struct TickerItem {
            #[serde(rename = "t")]
            t: u64,
        }
        let url = self.host.join("/future/market/v1/public/q/tickers")?;
        let rsp = self.client.get(url).send().await?;
        let status = rsp.status();
        let bytes = rsp.bytes().await?;
        if !status.is_success() {
            return Err(Error::new(
                std::str::from_utf8(&bytes).unwrap_or("xt http error"),
            ));
        }
        let resp: XtResp<Vec<TickerItem>> = sonic_rs::from_slice(&bytes)?;
        let items = resp.into_result("server_time")?;
        Ok(items.first().map(|x| x.t).unwrap_or_else(common::time_ms))
    }

    async fn get_fundings(&self) -> Result<Vec<base::Funding>, Error> {
        Ok(Vec::new())
    }

    async fn get_user_id(&self) -> Result<u64, Error> {
        let resp: XtResp<serde_json::Value> =
            self.authed_get("/future/user/v1/account/info", &()).await?;
        let v = resp.into_result("get_user_id")?;
        let user_id = v.get("userId").and_then(|x| x.as_u64()).unwrap_or_default();
        Ok(user_id)
    }

    async fn get_account(&self) -> Result<base::Account, Error> {
        let resp: XtResp<Vec<BalanceItem>> = self
            .authed_get("/future/user/v1/compat/balance/list", &())
            .await?;
        let items = resp.into_result("get_account")?;
        let mut acc = base::Account {
            exchange: EXCHANGE,
            ..Default::default()
        };
        for it in items {
            if it.coin.eq_ignore_ascii_case(base::USDT) {
                acc.balance = it.wallet_balance;
                acc.available_balance = it.amount; // amount = 净资产余额
                acc.frozen_balance =
                    it.open_order_margin_frozen + it.isolated_margin + it.crossed_margin;
                acc.margin_balance = it.total_amount; // totalAmount = 保证金余额
                acc.max_withdraw = it.amount;
                acc.unrealized_pnl = it.not_profit;
            }
        }
        Ok(acc)
    }

    async fn get_positions(&self) -> Result<Vec<base::Position>, Error> {
        let resp: XtResp<Vec<PositionItem>> = self
            .authed_get("/future/user/v1/position/list", &())
            .await?;
        let items = resp.into_result("get_positions")?;
        Ok(items
            .into_iter()
            .filter_map(|p| {
                if p.position_size.is_zero() {
                    return None;
                }
                // XT returns position_size in contracts; convert to base-asset quantity.
                let symbol = XtSwapRest::symbol_from_xt(&p.symbol);
                let contract_size = crate::swap::model::contract_size_by_base(&symbol.base);
                let position_side = if p.position_side == "LONG" {
                    base::PosSide::Long
                } else {
                    base::PosSide::Short
                };
                Some(base::Position {
                    exchange: EXCHANGE,
                    symbol,
                    position_side,
                    leverage: p.leverage,
                    entry_price: p.entry_price,
                    position_amt: p.position_size.abs() * contract_size,
                    unrealized_profit: Decimal::ZERO,
                    isolated: p.position_type == "ISOLATED",
                    initial_margin: p.isolated_margin,
                    ..Default::default()
                })
            })
            .collect())
    }

    async fn post_order(
        &self,
        mut order: base::Order,
        _params: Option<base::PostOrderParams>,
    ) -> Result<base::Order, Error> {
        if order.exchange != EXCHANGE && order.exchange != base::Exchange::default() {
            order.exchange = EXCHANGE;
        }
        XtSwapRest::ensure_client_order_id(&mut order);
        let params = _params.unwrap_or_default();

        // Apply position type and leverage before placing order (same as sync version).
        self.apply_position_settings_async(&order, &params).await;

        let is_cross = params.is_cross;
        let order_request = XtOrderReq::new(order.clone(), is_cross);
        let body = sonic_rs::to_string(&order_request).map_err(|e| Error::new(&e.to_string()))?;
        let resp: XtResp<serde_json::Value> = self
            .req(
                base::rest::Method::POST,
                "/future/trade/v1/order/create",
                &body,
                true,
            )
            .await?;
        let _ = resp.into_result("post_order")?;

        Ok(order)
    }

    async fn get_order(
        &self,
        _symbol: base::Symbol,
        order_id: base::OrderId<'_>,
    ) -> Result<base::Order, Error> {
        let resp: XtResp<OrderDetail> = self
            .authed_get(
                "/future/trade/v1/order/detail",
                &OrderDetailReq { order_id },
            )
            .await?;
        let item = resp.into_result("get_order")?;
        Ok(base::Order {
            exchange: EXCHANGE,
            symbol: base::Symbol::new(item.symbol.split('_').next().unwrap_or("BTC")),
            side: if item.order_side == "BUY" {
                base::Side::Buy
            } else {
                base::Side::Sell
            },
            typ: if item.order_type == "LIMIT" {
                base::OrderType::Limit
            } else {
                base::OrderType::Market
            },
            order_id: item.order_id.to_string(),
            custom_order_id: if item.client_order_id.is_empty() {
                None
            } else {
                Some(item.client_order_id)
            },
            amount: Decimal::from(item.orig_qty),
            filled_amount: Decimal::from(item.executed_qty),
            avg_price: item.avg_price,
            price: Some(item.price),
            state: XtSwapRest::order_state_from_xt(&item.state),
            ..Default::default()
        })
    }

    async fn cancel_order(
        &self,
        _symbol: base::Symbol,
        order_id: base::OrderId<'_>,
    ) -> Result<(), Error> {
        if order_id.is_empty() {
            return Err(Error::new("xt cancel_order requires orderId"));
        }
        let resp: XtResp<serde_json::Value> = self
            .authed_post_form(
                "/future/trade/v1/order/cancel",
                vec![("orderId".to_string(), order_id.to_string())],
            )
            .await?;
        let _ = resp.into_result("cancel_order")?;
        Ok(())
    }

    async fn cancel_all_orders(&self, symbol: base::Symbol) -> Result<(), Error> {
        let sym = XtSwapRest::symbol_to_xt(&symbol);
        let resp: XtResp<bool> = self
            .authed_post_form(
                "/future/trade/v1/order/cancel-all",
                vec![("symbol".to_string(), sym)],
            )
            .await?;
        let _ = resp.into_result("cancel_all_orders")?;
        Ok(())
    }

    async fn set_leverage(&self, symbol: base::Symbol, leverage: u8) -> Result<Decimal, Error> {
        // XT requires positionSide, choose LONG as default for configuration.
        let sym = XtSwapRest::symbol_to_xt(&symbol);
        let resp: XtResp<serde_json::Value> = self
            .authed_post_form(
                "/future/user/v1/position/adjust-leverage",
                vec![
                    ("symbol".to_string(), sym),
                    ("positionSide".to_string(), "LONG".to_string()),
                    ("leverage".to_string(), leverage.to_string()),
                ],
            )
            .await?;
        let _ = resp.into_result("set_leverage")?;
        Ok(Decimal::MAX)
    }

    async fn is_dual_side(&self) -> Result<bool, Error> {
        // XT futures order API requires positionSide, effectively hedge-mode style.
        Ok(true)
    }

    async fn get_open_orders(&self) -> Result<Vec<base::Order>, Error> {
        let resp: XtResp<Vec<OpenOrderItem>> = self
            .authed_post_form("/future/trade/v1/order/list-open-order", vec![])
            .await?;
        let items = resp.into_result("get_open_orders")?;
        Ok(items
            .into_iter()
            .map(|it| base::Order {
                exchange: EXCHANGE,
                symbol: base::Symbol::new(it.symbol.split('_').next().unwrap_or("BTC")),
                side: if it.order_side == "BUY" {
                    base::Side::Buy
                } else {
                    base::Side::Sell
                },
                typ: if it.order_type == "LIMIT" {
                    base::OrderType::Limit
                } else {
                    base::OrderType::Market
                },
                order_id: it.order_id,
                custom_order_id: it.client_order_id.filter(|s| !s.is_empty()),
                amount: it.orig_qty,
                filled_amount: it.executed_qty,
                avg_price: it.avg_price,
                price: Some(it.price),
                state: XtSwapRest::order_state_from_xt(&it.state),
                ..Default::default()
            })
            .collect())
    }
}
