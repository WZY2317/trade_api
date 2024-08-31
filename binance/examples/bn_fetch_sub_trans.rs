use binance::BinanceSpotRest;
use ex_core::{AccountBase, ExConfig};

fn main() {
    let args = std::env::args().collect::<Vec<String>>();
    let rest = BinanceSpotRest::new(ExConfig {
        key: args[1].clone(),
        secret: args[2].clone(),
        ..Default::default()
    });

    let sub_trans = rest
        .fetch_sub_transfer_history(None, args.get(3).map(ToString::to_string))
        .unwrap();

    for item in sub_trans {
        println!("{}", sonic_rs::to_string(&item).unwrap());
    }
}
