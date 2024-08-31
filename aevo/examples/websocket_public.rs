use aevo::ws::AevoWs;
use ex_core::{ExchangeWsBase, Symbol};

fn main() {
    let mut ws = AevoWs::new(&Default::default());

    ws.subscribe_booktickers(
        vec![Symbol::new("PEPE"), "SOL".into()],
        Box::new(|bt| {
            println!("{:?}", bt);
        }),
    );

    ws.run(Box::new(|_msg| {}));
}
