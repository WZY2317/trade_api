use codegen::enum_dispatch_codegen;

fn main() {
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let ws_trait_ast = codegen::parse_file_to_ast("../ex_core/src/ws.rs");
    let rest_trait_ast = codegen::parse_file_to_ast("../ex_core/src/rest.rs");
    let ws_enum_ast = codegen::parse_file_to_ast("src/base/ws.rs");
    let rest_enum_ast = codegen::parse_file_to_ast("src/base/rest.rs");
    for (trait_name, trait_ast, enum_name, enum_ast) in [
        ("AsyncWs", &ws_trait_ast, "AsyncWsImpl", &ws_enum_ast),
        ("ExchangeWsBase", &ws_trait_ast, "Ws", &ws_enum_ast),
        (
            "AsyncRest",
            &rest_trait_ast,
            "AsyncRestImpl",
            &rest_enum_ast,
        ),
        ("MarketBase", &rest_trait_ast, "Rest", &rest_enum_ast),
        ("AccountBase", &rest_trait_ast, "Rest", &rest_enum_ast),
        ("OrderBase", &rest_trait_ast, "Rest", &rest_enum_ast),
        ("ExchangeBase", &rest_trait_ast, "Rest", &rest_enum_ast),
    ] {
        enum_dispatch_codegen(trait_name, trait_ast, enum_name, enum_ast, &out_dir);
    }
    println!("cargo:rerun-if-changed=../ex_core/src/ws.rs");
    println!("cargo:rerun-if-changed=../ex_core/src/rest.rs");
    println!("cargo:rerun-if-changed=src/base/ws.rs");
    println!("cargo:rerun-if-changed=src/base/rest.rs");
}
