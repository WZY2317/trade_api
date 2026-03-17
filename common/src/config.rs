use std::fs::File;
use std::io::Read;
use toml::from_str;

#[derive(Debug, serde::Deserialize, Clone)]
pub struct Config {
    pub symbol: String,
    pub exchange: String,
}

impl Config {
    pub fn new(file_path: &str) -> Result<Config, Box<dyn std::error::Error>> {
        // 打开文件并读取内容
        let mut file = File::open(file_path).expect(file_path);
        let mut contents = String::new();
        file.read_to_string(&mut contents)?;

        // 解析 TOML 数据到 Config 结构体
        let config: Config = from_str(&contents)?;

        Ok(config)
    }
}
