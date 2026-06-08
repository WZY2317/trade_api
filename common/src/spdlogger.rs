use spdlog::{
    formatter::{pattern, PatternFormatter},
    prelude::*,
    sink::{AsyncPoolSink, RotatingFileSink, RotationPolicy},
};

use std::time::Duration;
use std::{env, path::PathBuf, sync::Arc};

use crate::Error;
//单个文件限制512 兆文件大小
const LOGFILESIZE: u64 = 1024 * 1024 * 512;
//const MAXFILECOUNT: usize = 24 * 7;
const ENV_LOG_STRATEGY: &str = "LOG_STRATEGY_TIME";

const ENV_LOG_LEVEL: &str = "RUST_LOG";
const ENV_LOG_FILE_NAME: &str = "LOG_FILE_NAME";

const HOURLY_FILE_NUMBER: usize = 24 * 7;
const DAILY_FILE_NUMBER: usize = 14;
static mut MAXFILECOUNT: usize = DAILY_FILE_NUMBER;
pub fn init_logger() {
    init_logger_with_result(None).unwrap();
}

pub fn init_logger_with_filename(filename: Option<String>) {
    init_logger_with_result(filename).unwrap();
}

pub fn init_async_logger_with_filename(filename: Option<String>) {
    init_logger_async_with_result(filename).unwrap();
}

pub fn init_async_logger() {
    match init_logger_async_with_result(None) {
        Ok(_) => {
            log::info!("日志初始化成功");
        }
        Err(_) => {
            log::info!("日志初始化失败");
        }
    }
}

//export LOG_STRATEGY=hourly;

fn env_log_strategy() -> RotationPolicy {
    //同时设置文件大小和时间策略, 优先按照时间策略执行
    match env::var(ENV_LOG_STRATEGY) {
        Ok(value) => match value.as_str() {
            "hourly" => {
                unsafe {
                    MAXFILECOUNT = HOURLY_FILE_NUMBER;
                }
                return RotationPolicy::Hourly;
            }
            "daily" => {
                return RotationPolicy::Daily { hour: 0, minute: 0 };
            }
            "size" => {
                return RotationPolicy::FileSize(LOGFILESIZE);
            }

            _ => {
                log::info!("按小时拆分策略日志启动");
            }
        },
        Err(_) => {
            log::info!("按小时拆分策略日志启动");
        }
    }

    //默认按照天策略执行
    RotationPolicy::Daily { hour: 0, minute: 0 }
}

fn env_level() -> Level {
    match env::var(ENV_LOG_LEVEL) {
        Ok(value) => match value.to_ascii_lowercase().as_str() {
            "debug" => return Level::Debug,

            "info" => return Level::Info,

            "warn" => return Level::Warn,

            "error" => return Level::Error,

            "trace" => return Level::Trace,

            "critical" => return Level::Critical,

            _ => return Level::Info,
        },
        Err(_) => {
            log::info!("使用默认日志等级info");
        }
    }

    Level::Info
}

pub fn init_logger_with_result(filename: Option<String>) -> Result<(), Error> {
    let log_path = get_log_path(filename);
    let formatter: Box<PatternFormatter<_>> = Box::new(PatternFormatter::new(pattern!(
        "[{date} {time}.{millisecond}]  {^[{level}]} [{module_path}:{line}] {payload}{eol}"
    )));
    let max_files;
    unsafe { max_files = MAXFILECOUNT }

    let hourly: Arc<RotatingFileSink> = Arc::new(
        RotatingFileSink::builder()
            .base_path(log_path)
            .max_files(max_files)
            .rotation_policy(env_log_strategy())
            .formatter(formatter)
            .build()?,
    );

    let logger = Logger::builder().sink(hourly).build()?;

    let arc_log = Arc::new(logger);

    arc_log.set_flush_period(Some(Duration::from_secs(5)));
    let _ = spdlog::init_log_crate_proxy();
    arc_log.set_level_filter(LevelFilter::MoreSevereEqual(env_level()));
    let proxy: &'static spdlog::LogCrateProxy = spdlog::log_crate_proxy();
    log::set_max_level(log::LevelFilter::Trace);
    log::trace!("init logger");

    proxy.set_logger(Some(arc_log.clone()));
    spdlog::set_default_logger(arc_log);

    Ok(())
}

fn get_log_path(filename: Option<String>) -> PathBuf {
    let log_file_name = env::var(ENV_LOG_FILE_NAME)
        .unwrap_or_else(|_| filename.unwrap_or_else(|| "logs/trade_api.log".to_string()));

    env::current_dir().unwrap().join(log_file_name)
}

pub fn init_logger_async_with_result(filename: Option<String>) -> Result<(), Error> {
    let log_path = get_log_path(filename);
    let formatter: Box<PatternFormatter<_>> = Box::new(PatternFormatter::new(pattern!(
        "[{date} {time}.{millisecond}]  {^[{level}]} [{module_path}:{line}] {payload}{eol}"
    )));

    let max_files;
    unsafe { max_files = MAXFILECOUNT }
    let hourly: Arc<RotatingFileSink> = Arc::new(
        RotatingFileSink::builder()
            .base_path(log_path)
            .max_files(max_files)
            .formatter(formatter)
            .rotation_policy(env_log_strategy())
            .build()?,
    );

    // Building a `AsyncPoolSink`.
    // Log and flush operations with this sink will be processed asynchronously.
    let async_pool_sink: Arc<AsyncPoolSink> =
        Arc::new(AsyncPoolSink::builder().sink(hourly).build().unwrap());

    let logger: Arc<Logger> = Arc::new(Logger::builder().sink(async_pool_sink).build()?);

    logger.set_flush_period(Some(Duration::from_secs(5)));
    let _ = spdlog::init_log_crate_proxy();
    let proxy: &'static spdlog::LogCrateProxy = spdlog::log_crate_proxy();
    logger.set_level_filter(LevelFilter::MoreSevereEqual(env_level()));

    log::set_max_level(log::LevelFilter::Trace);
    log::info!("this is a log from other crate");
    proxy.set_logger(Some(logger.clone()));

    spdlog::set_default_logger(logger);

    Ok(())
}

#[test]
#[ignore]
fn test_spd_logger() {
    use std::thread;

    let _ = init_logger_with_result(None);

    for i in 0..10000 {
        log::debug!("debug");

        log::info!("var = {}", i);

        log::warn!("warn");

        thread::sleep(Duration::from_secs(1));
    }
}

#[test]
#[ignore]
fn test_async_spd_logger() {
    use std::thread;
    let _ = init_logger_async_with_result(None);

    for i in 0..10000 {
        log::debug!("debug");

        log::info!("var = {}", i);

        log::warn!("warn");
        log::error!("这是一个error");
        thread::sleep(Duration::from_secs(1));
    }
}
