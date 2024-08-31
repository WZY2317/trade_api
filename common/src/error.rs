pub struct Error {
    msg: String,
    pub reason: ErrReason,
}

impl Error {
    #[track_caller]
    pub fn new(msg: &str) -> Self {
        let loc = std::panic::Location::caller();
        let file = loc.file();
        let len = file.len();
        let file = if file.len() > 24 {
            &file.as_bytes()[len - 24..]
        } else {
            file.as_bytes()
        };
        let file = unsafe { std::str::from_utf8_unchecked(file) };
        let line = loc.line();
        Self {
            msg: format!("{msg} at {file}:{line}"),
            reason: ErrReason::default(),
        }
    }
    pub fn reason(mut self, reason: ErrReason) -> Self {
        self.reason = reason;
        self
    }
}

#[macro_export]
macro_rules! err {
    ($($arg:tt)*) => {{
        let res = format!($($arg)*);
        $crate::error::Error::new(&res)
    }}
}

impl<E: std::error::Error> From<E> for Error {
    #[track_caller]
    fn from(value: E) -> Self {
        Self::new(&value.to_string())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if self.reason == ErrReason::default() {
            self.msg.fmt(f)
        } else {
            write!(f, "{} {:?}", self.msg, self.reason)
        }
    }
}

impl std::fmt::Debug for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if self.reason == ErrReason::default() {
            std::fmt::Display::fmt(&self.msg, f)
        } else {
            write!(f, "{} {:?}", self.msg, self.reason)
        }
    }
}

#[derive(Default, PartialEq)]
pub enum ErrReason {
    #[default]
    None,
    TooManyRequest,
    /// gate: INSUFFICIENT_AVAILABLE
    BalanceNotEnough,
    /// create order error
    /// binance: -5022 GTX_ORDER_REJECT, gate: POC_FILL_IMMEDIATELY
    MakerOnlyImmediateFill,
    /// cancel order error
    /// binance: -2011
    OrderNotFound,
    InstrumentNotFound,
    /// Precision is over the maximum defined for this asset
    /// binance: -1111
    BadPrecision,

    CookieExpired,
}

impl std::fmt::Debug for ErrReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::None => write!(f, ""),
            Self::TooManyRequest => write!(f, "请求太频繁"),
            Self::BalanceNotEnough => write!(f, "余额不足"),
            Self::MakerOnlyImmediateFill => write!(f, "会立即成交"),
            Self::OrderNotFound => write!(f, "订单ID找不到"),
            Self::InstrumentNotFound => write!(f, "Instrument找不到"),
            Self::BadPrecision => write!(f, "精度超过限制"),
            Self::CookieExpired => write!(f, "Cookie过期"),
        }
    }
}

impl ErrReason {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

pub type Res<T> = Result<T, Error>;
