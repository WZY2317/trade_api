use crate::pm::rest::path::{PATH_MARGIN_LOAN, PATH_REPAY_LOAD};
use crate::swap::rest::{BinanceRest, BnAsyncRest, BnRest};

use super::model::*;
use super::swap::model::{
    BnSymbol, CancelOrderRequest, NewOrderRequest, OrderResponse, TrivialResponse, UM_SYMBOL,
};
use super::swap::rest::BinanceSwapRest;
use common::Error;
use ex_core::{
    AccountBase, AsyncRest, ExConfig, Exchange, Funding, MarginOrderResponse, Order, OrderBase,
    OrderId, PostOrderParams, Symbol,Asset
};
use rust_decimal::Decimal;
use std::ops::Deref;
use url::Url;

pub const EXCHANGE: Exchange = Exchange::BinancePm;

mod path {
    pub const UMORDER: &str = "/papi/v1/um/order";
    pub const PATH_UMEXCHANGE_INFO: &str = "/dapi/v1/exchangeInfo";
    pub const PATH_CMEXCHANGE_INFO: &str = "/papi/v1/cm/order";
    pub const PATH_MARGIN_ORDER: &str = "/papi/v1/margin/order";
    pub const PATH_MARGIN_OPEN_ORDER: &str = "/papi/v1/margin/openOrder";
    pub const PATH_MARGIN_LOAN: &str = "/papi/v1/marginLoan";
    pub const PATH_REPAY_LOAD: &str = "/papi/v1/repayLoan";
    pub const ACCOUNT: &str = "/papi/v1/balance";
    pub const PM_ACCOUNT: &str = "/papi/v1/account";
    pub const UM_POSITION_RISK: &str = "/papi/v1/um/positionRisk";
    pub const CM_POSITION_RISK: &str = "/papi/v1/cm/positionRisk";
    #[allow(dead_code)]
    pub const UM_OPEN_ORDERS: &str = "/papi/v1/um/openOrders";
    pub const UM_OPEN_ORDER: &str = "/papi/v1/um/openOrder";
    #[allow(dead_code)]
    pub const CM_OPEN_ORDERS: &str = "/papi/v1/cm/openOrders";
    #[allow(dead_code)]
    pub const UM_ACCOUNT: &str = "/papi/v1/um/account";
    #[allow(dead_code)]
    pub const CM_ACCOUNT: &str = "/papi/v1/cm/account";
    pub const PM_BALANCE: &str = "/papi/v1/balance";
}

#[derive(Clone)]
#[allow(dead_code)]
pub struct BnPm(Url);
impl BnRest for BnPm {
    fn new(url: Url) -> Self {
        Self(url)
    }
    fn url(&self) -> &Url {
        &self.0
    }
    fn is_spot() -> bool {
        false
    }
    fn is_pm() -> bool {
        true
    }
}

pub struct BinancePmSwapRest(BinanceSwapRest);
impl Deref for BinancePmSwapRest {
    type Target = BinanceSwapRest;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl BinancePmSwapRest {
    pub fn um_exchange_info(&self) -> Result<ExchangeInfo, Error> {
        let host: Url = "https://dapi.binance.com".parse().unwrap();
        let url = host.join(path::PATH_UMEXCHANGE_INFO)?;
        let address = url.as_str();
        let body: String = self.client.get(address).call()?.into_string()?;
        let info: ExchangeInfo = sonic_rs::from_str(&body)?;
        Ok(info)
    }
    pub fn new(config: ExConfig) -> Self {
        let url: Url = "https://papi.binance.com".parse().unwrap();
        Self(BinanceRest {
            host: BnRest::new(url.clone()),
            client: common::agent::new_agent(
                url.host().unwrap().to_string(),
                config.proxy.as_deref(),
            ),
            config,
        })
    }
    //相当于现货下单
    pub fn post_margin_order(&self, order: Order) -> Result<MarginOrderResponse, Error> {
        if order.exchange != EXCHANGE {
            return Err(Error::new("only supports binance pm"));
        }
        let margin_order_request = MarginOrderRequest::new(&order);
        log::debug!("post binance margin order: {:?}", &margin_order_request);
        let order_resp: BnMarginOrderResponse =
            self.post(path::PATH_MARGIN_ORDER, &margin_order_request)?;
        Ok(order_resp.into())
    }
    pub fn cancel_margin_order(&self, symbol: Symbol, order_id: OrderId) -> Result<Order, Error> {
        let cancel_request = CancelOrderRequest {
            symbol: BnSymbol::new(symbol, false),
            order_id,
        };
        let res: CancelOrderRes =
            self.req_signed("DELETE", path::PATH_MARGIN_ORDER, &cancel_request)?;
        Ok(res.into())
    }
    pub fn margin_loan_order(&self, asset: String, amount: Decimal) -> Result<u64, Error> {
        let req = MarginLoanOrder::new(&asset, amount);
        let res: LoanResponse = self.post(PATH_MARGIN_LOAN, &req)?;
        Ok(res.tran_id)
    }
    pub fn repay_load_order(&self, asset: String, amount: Decimal) -> Result<u64, Error> {
        let req = MarginLoanOrder::new(&asset, amount);
        let res: LoanResponse = self.post(PATH_REPAY_LOAD, &req)?;
        Ok(res.tran_id)
    }
    ///cm 为 永续币本位合约
    pub fn post_order_cm(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        if order.exchange != EXCHANGE {
            return Err(Error::new("only supports binance  pm futures"));
        }
        let order_request = OrderRequest::new_cm_order(
            &order,
            params
                .clone()
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .is_dual_side,
            params
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .price_match,
        );
        log::debug!("post binance order: {:?}", &order_request);

        let order_resp: OrderResponse = self.post(path::PATH_CMEXCHANGE_INFO, &order_request)?;
        order.order_id = order_resp.order_id.to_string();
        order.custom_order_id = Some(order_resp.client_order_id);

        log::info!("post_order {order:?}");

        Ok(order)
    }
    pub fn cancel_order_cm(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let symbol = UM_SYMBOL.get(&symbol.base).cloned().unwrap();
        let cancel_request = CancelOrderReq { symbol, order_id };
        let _: TrivialResponse =
            self.req_signed("DELETE", path::PATH_CMEXCHANGE_INFO, &cancel_request)?;
        Ok(())
    }
    pub fn get_account(&self) -> Result<Vec<PmAccountInfo>, Error> {
        let accounts = self.get_signed::<_, Vec<PmAccountInfo>>(path::ACCOUNT, &())?;
        Ok(accounts)
    }
}
impl OrderBase for BinancePmSwapRest {
    fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        #[cfg(debug_assertions)]
        if order.exchange != EXCHANGE {
            return Err(Error::new("only supports binance  pm futures"));
        }

        let order_request = NewOrderRequest::new(
            &order,
            params
                .clone()
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .is_dual_side,
            params
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .price_match,
        );
        log::debug!("post binance order: {:?}", &order_request);

        let order_resp: OrderResponse = self.post(path::UMORDER, &order_request)?;
        order.order_id = order_resp.order_id.to_string();
        order.custom_order_id = Some(order_resp.client_order_id);

        log::info!("post_order {order:?}");

        Ok(order)
    }
    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let cancel_request = CancelOrderRequest {
            symbol: BnSymbol::new(symbol, false),
            order_id,
        };

        let _: TrivialResponse = self.req_signed("DELETE", path::UMORDER, &cancel_request)?;
        Ok(())
    }
}
impl AccountBase for BinancePmSwapRest {}

// ============================================================
// 异步 REST 版本 — 参照 BnSwapAsyncRest 模式
// ============================================================

/// 异步 HTTP 客户端（复用 swap 的 BnAsyncRest），PM 专用 URL 已在 bn_rest_url 中处理
pub type BnPmAsyncRest = BnAsyncRest<BnPm>;

/// PM 异步 REST 封装，实现 AsyncRest trait
pub struct BinancePmSwapAsyncRest(BnPmAsyncRest);

impl Deref for BinancePmSwapAsyncRest {
    type Target = BnPmAsyncRest;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl BinancePmSwapAsyncRest {
    pub fn new(config: ExConfig) -> Self {
        Self(BnAsyncRest::new(config))
    }
    pub async fn get_coin_account(&self) -> Result<Vec<Asset>, Error> {
        let cm_asset: CMAccountRes = self.get_signed(path::CM_ACCOUNT, &()).await?;
        Ok(cm_asset
            .assets
            .into_iter()
            .map(|it| it.into())
            .filter(|a: &Asset| a.balance > Decimal::ZERO )
            .collect())
    }
    /// 查询账户余额，asset 非空时返回单个资产，空字符串时返回全部资产
    pub async fn get_balance(&self, asset: &str) -> Result<Vec<PmAccountInfo>, Error> {
        let query = BalanceQuery { asset };
        if asset.is_empty() {
            // 不带 asset 参数 → 返回 Vec
            let list: Vec<PmAccountInfo> = self.get_signed(path::PM_BALANCE, &query).await?;
            Ok(list)
        } else {
            // 带 asset 参数 → 返回单个对象，包装成 Vec 统一返回
            let info: PmAccountInfo = self.get_signed(path::PM_BALANCE, &query).await?;
            Ok(vec![info])
        }
    }
    /// UM 合约下单（美元本位永续）
    pub async fn post_um_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        #[cfg(debug_assertions)]
        if order.exchange != EXCHANGE {
            return Err(Error::new("only supports binance pm futures"));
        }
        let p = params.ok_or_else(|| Error::new("post order params can't be empty"))?;
        let order_request = NewOrderRequest::new(&order, p.is_dual_side, p.price_match);
        log::debug!("[async] post binance pm um order: {:?}", &order_request);
        let order_resp: OrderResponse = self.post(path::UMORDER, &order_request).await?;
        order.order_id = order_resp.order_id.to_string();
        order.custom_order_id = Some(order_resp.client_order_id);
        log::info!("[async] post_um_order {order:?}");
        Ok(order)
    }
    /// 查 UM 当前挂单 GET /papi/v1/um/openOrder
    /// orderId 或 origClientOrderId 至少填一个
    pub async fn get_um_order(
        &self,
        symbol: Symbol,
        order_id: Option<OrderId<'_>>,
        orig_client_order_id: Option<&str>,
    ) -> Result<Order, Error> {
        let query = GetOrderRequest {
            symbol: BnSymbol::new(symbol, false),
            order_id,
            orig_client_order_id,
        };
        let resp: OpenOrderResponse = self
            .get_signed(path::UM_OPEN_ORDER, &query)
            .await?;
        Ok(resp.into())
    }
    /// CM 合约下单（币本位永续）
    pub async fn post_cm_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        #[cfg(debug_assertions)]
        if order.exchange != EXCHANGE {
            return Err(Error::new("only supports binance pm futures"));
        }
        let p = params.ok_or_else(|| Error::new("post order params can't be empty"))?;
        let order_request = OrderRequest::new_cm_order(&order, p.is_dual_side, p.price_match);
        log::debug!("[async] post binance pm cm order: {:?}", &order_request);
        let order_resp: OrderResponse = self
            .post(path::PATH_CMEXCHANGE_INFO, &order_request)
            .await?;
        order.order_id = order_resp.order_id.to_string();
        order.custom_order_id = Some(order_resp.client_order_id);
        log::info!("[async] post_cm_order {order:?}");
        Ok(order)
    }

    /// 取消 UM 合约订单
    pub async fn cancel_um_order(
        &self,
        symbol: Symbol,
        order_id: OrderId<'_>,
    ) -> Result<(), Error> {
        let cancel_request = CancelOrderRequest {
            symbol: BnSymbol::new(symbol, false),
            order_id,
        };
        let _: TrivialResponse = self
            .req(
                ex_core::Method::DELETE,
                path::UMORDER,
                &cancel_request,
                true,
            )
            .await?;
        Ok(())
    }

    /// 取消 CM 合约订单
    pub async fn cancel_cm_order(
        &self,
        symbol: Symbol,
        order_id: OrderId<'_>,
    ) -> Result<(), Error> {
        let symbol = UM_SYMBOL.get(&symbol.base).cloned().unwrap();
        let cancel_request = CancelOrderReq { symbol, order_id };
        let _: TrivialResponse = self
            .req(
                ex_core::Method::DELETE,
                path::PATH_CMEXCHANGE_INFO,
                &cancel_request,
                true,
            )
            .await?;
        Ok(())
    }

    /// 杠杆账户下单（相当于现货下单）
    pub async fn post_margin_order(&self, order: Order) -> Result<MarginOrderResponse, Error> {
        if order.exchange != EXCHANGE {
            return Err(Error::new("only supports binance pm"));
        }
        let margin_order_request = MarginOrderRequest::new(&order);
        log::debug!(
            "[async] post binance pm margin order: {:?}",
            &margin_order_request
        );
        let order_resp: BnMarginOrderResponse = self
            .post(path::PATH_MARGIN_ORDER, &margin_order_request)
            .await?;
        Ok(order_resp.into())
    }
    pub async fn get_margin_order(
        &self,
        symbol: Symbol,
        order_id: Option<&str>,
        orig_client_order_id: Option<&str>,
    ) -> Result<MarginOrderQueryResp, Error> {
        let query = GetOrderRequest {
            symbol: BnSymbol::new(symbol, false),
            order_id,
            orig_client_order_id,
        };
        let resp: MarginOrderQueryResp = self
            .get_signed(path::PATH_MARGIN_OPEN_ORDER, &query)
            .await?;
        Ok(resp)
    }
    /// 取消杠杆账户订单
    pub async fn cancel_margin_order(
        &self,
        symbol: Symbol,
        order_id: OrderId<'_>,
    ) -> Result<Order, Error> {
        let cancel_request = CancelOrderRequest {
            symbol: BnSymbol::new(symbol, false),
            order_id,
        };
        let res: CancelOrderRes = self
            .req(
                ex_core::Method::DELETE,
                path::PATH_MARGIN_ORDER,
                &cancel_request,
                true,
            )
            .await?;
        Ok(res.into())
    }

    /// 杠杆借贷
    pub async fn margin_loan_order(&self, asset: String, amount: Decimal) -> Result<u64, Error> {
        let req = MarginLoanOrder::new(&asset, amount);
        let res: LoanResponse = self.post(PATH_MARGIN_LOAN, &req).await?;
        Ok(res.tran_id)
    }

    /// 杠杆还款
    pub async fn repay_load_order(&self, asset: String, amount: Decimal) -> Result<u64, Error> {
        let req = MarginLoanOrder::new(&asset, amount);
        let res: LoanResponse = self.post(PATH_REPAY_LOAD, &req).await?;
        Ok(res.tran_id)
    }

    /// 获取 PM 账户信息（返回 PM 专用结构体）
    pub async fn get_pm_account(&self) -> Result<Vec<PmAccountInfo>, Error> {
        // /papi/v1/balance 按资产分类的余额
        let accounts = self
            .get_signed::<_, Vec<PmAccountInfo>>(path::ACCOUNT, &())
            .await?;
        Ok(accounts)
    }

    /// 获取 PM 账户总览信息
    pub async fn get_pm_account_v2(&self) -> Result<PmAccountInfoV2, Error> {
        // /papi/v1/account 账户总览
        let info: PmAccountInfoV2 = self.get_signed(path::PM_ACCOUNT, &()).await?;
        Ok(info)
    }

    /// UM 合约交易品信息
    pub async fn um_exchange_info(&self) -> Result<ExchangeInfo, Error> {
        // 注意：这个接口用的是 dapi.binance.com 而非 papi.binance.com
        // BnAsyncRest 默认使用 papi URL，此处需要特殊处理
        // 暂时返回 not implemented，后续可用 BnAsyncRest 的 raw req 实现
        Err(common::err!(
            "um_exchange_info async: use CM exchange info from dapi endpoint"
        ))
    }
}

#[allow(async_fn_in_trait)]
impl AsyncRest for BinancePmSwapAsyncRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    async fn server_time(&self) -> Result<u64, Error> {
        Err(common::err!("not implemented"))
    }

    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        Err(common::err!("not implemented"))
    }

    async fn get_user_id(&self) -> Result<u64, Error> {
        Err(common::err!("not implemented"))
    }

    async fn get_account(&self) -> Result<ex_core::Account, Error> {
        // /papi/v1/account 账户信息
        let info: PmAccountInfoV2 = self.get_signed(path::PM_ACCOUNT, &()).await?;
        Ok(ex_core::Account {
            exchange: EXCHANGE,
            balance: info.account_equity,
            available_balance: info.account_equity,
            margin_balance: info.account_maint_margin,
            unrealized_pnl: Decimal::ZERO,
            max_withdraw: info.virtual_max_withdraw_amount,
            ..Default::default()    
        })
    }

    async fn get_positions(&self) -> Result<Vec<ex_core::Position>, Error> {
        // /papi/v1/um/positionRisk
        let um: Vec<PmPositionRisk> = self.get_signed(path::UM_POSITION_RISK, &()).await?;
        // /papi/v1/cm/positionRisk
        let cm: Vec<PmPositionRisk> = self.get_signed(path::CM_POSITION_RISK, &()).await?;
        let all: Vec<ex_core::Position> = um.into_iter().chain(cm).map(Into::into).collect();
        Ok(all)
    }

    async fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        #[cfg(debug_assertions)]
        if order.exchange != EXCHANGE {
            return Err(Error::new("only supports binance pm futures"));
        }

        let order_request = NewOrderRequest::new(
            &order,
            params
                .clone()
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .is_dual_side,
            params
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .price_match,
        );
        log::debug!("post binance pm order: {:?}", &order_request);

        let order_resp: OrderResponse = self.post(path::UMORDER, &order_request).await?;
        order.order_id = order_resp.order_id.to_string();
        order.custom_order_id = Some(order_resp.client_order_id);

        log::info!("post_order {order:?}");

        Ok(order)
    }

    async fn cancel_order(
        &self,
        symbol: Symbol,
        order_id: ex_core::OrderId<'_>,
    ) -> Result<(), Error> {
        let cancel_request = CancelOrderRequest {
            symbol: BnSymbol::new(symbol, false),
            order_id,
        };

        let _: TrivialResponse = self
            .req(
                ex_core::Method::DELETE,
                path::UMORDER,
                &cancel_request,
                true,
            )
            .await?;
        Ok(())
    }

    async fn set_leverage(&self, _symbol: Symbol, _leverage: u8) -> Result<Decimal, Error> {
        Err(common::err!("not implemented"))
    }
}
