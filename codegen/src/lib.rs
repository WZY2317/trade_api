use quote::quote;
use std::fs;
use syn::Ident;
use syn::{
    parse_file, punctuated::Punctuated, token::Comma, visit::Visit, File, Item, ItemEnum,
    ReturnType, TraitItemFn,
};

struct TraitMethods {
    methods: Vec<TraitItemFn>,
}

impl<'ast> Visit<'ast> for TraitMethods {
    #[allow(dead_code)]
    fn visit_trait_item_fn(&mut self, ast_node: &'ast syn::TraitItemFn) {
        self.methods.push(ast_node.clone());
    }
}

pub fn parse_file_to_ast(path: &'static str) -> File {
    let content = fs::read_to_string(path).unwrap_or_else(|e| panic!("{path} read_to_string {e}"));
    parse_file(&content).unwrap_or_else(|e| panic!("{path} syn::parse_file {e}"))
}

pub fn enum_dispatch_codegen(
    trait_name: &'static str,
    trait_ast: &File,
    enum_name: &'static str,
    enum_ast: &File,
    output_dir: &str,
) {
    let trait_ident = Ident::new(trait_name, proc_macro2::Span::call_site());
    let enum_ident = Ident::new(enum_name, proc_macro2::Span::call_site());

    let codegen_rs_path = format!(
        "{output_dir}/impl_{trait_}_for_{enum_}.rs",
        trait_ = trait_name.to_ascii_lowercase(),
        enum_ = enum_name.to_ascii_lowercase()
    );

    let mut trait_methods = TraitMethods {
        methods: Vec::new(),
    };
    let mut db_impl_variants = Punctuated::<(Ident, syn::Type), Comma>::new();

    // 找到trait定义
    for item in &trait_ast.items {
        if let Item::Trait(item_trait) = item {
            if item_trait.ident == trait_ident {
                trait_methods.visit_item_trait(item_trait);
            }
        }
    }

    // 找到enum定义
    for item in &enum_ast.items {
        if let Item::Enum(ItemEnum {
            ident, variants, ..
        }) = item
        {
            if *ident != enum_ident {
                continue;
            }
            for variant in variants {
                if let syn::Fields::Unnamed(ref fields) = variant.fields {
                    if let Some(field) = fields.unnamed.first() {
                        db_impl_variants.push_value((variant.ident.clone(), field.ty.clone()));
                        db_impl_variants.push_punct(Comma::default());
                    }
                }
            }
        }
    }

    // 根据trait方法和enum变体生成实现
    let method_impls = trait_methods.methods.iter().map(|method| {
        let method_ident = &method.sig.ident;
        let method_outputs = match &method.sig.output {
            ReturnType::Type(_, ty) => quote! { #ty },
            ReturnType::Default => quote! { () },
        };
        let call_args: Vec<_> = method
            .sig
            .inputs
            .iter()
            .filter_map(|arg| {
                if let syn::FnArg::Typed(pat_type) = arg {
                    let pat = &pat_type.pat;
                    Some(quote! { #pat })
                } else {
                    None
                }
            })
            .collect();

        let async_ = method.sig.asyncness;
        let await_ = async_.map(|_| quote! { .await });

        let match_arms = db_impl_variants.iter().map(|(variant_ident, _)| {
            quote! {
                #enum_ident::#variant_ident(x) => x.#method_ident(#(#call_args),*)#await_,
            }
        });

        let fn_args_define = &method.sig.inputs;

        quote! {
            #async_ fn #method_ident(#fn_args_define) -> #method_outputs {
                match self {
                    #(#match_arms)*
                }
            }
        }
    });

    let generated = quote! {
        use super::prelude::*;
        impl #trait_ident for #enum_ident {
            #(#method_impls)*
        }
    };

    // 写入codegen文件
    fs::write(&codegen_rs_path, generated.to_string()).expect("Unable to write codegen file");
    std::process::Command::new("rustfmt")
        .arg("--edition=2021")
        .arg(codegen_rs_path)
        .spawn()
        .unwrap()
        .wait()
        .unwrap();
}
