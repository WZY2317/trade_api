use xt::test_support::*;

#[test]
fn test_build_sorted_query_sorts_keys() {
    let q = build_sorted_query(vec![
        ("b".to_string(), "2".to_string()),
        ("a".to_string(), "1".to_string()),
        ("c".to_string(), "hello world".to_string()),
    ]);
    assert_eq!(q, "a=1&b=2&c=hello+world");
}

#[test]
fn test_futures_unencrypted_string_body_format() {
    let s = futures_unencrypted_string_body(
        "APPKEY",
        1641446237201,
        "/future/user/v1/balance/detail",
        r#"coin=btc"#,
    );
    assert_eq!(
        s,
        "validate-appkey=APPKEY&validate-timestamp=1641446237201#/future/user/v1/balance/detail#coin=btc"
    );
}

#[test]
fn test_hmac_sha256_hex_matches_docs_example() {
    // Standard HMAC-SHA256 test vector.
    // key="key", msg="The quick brown fox jumps over the lazy dog"
    let secret = "key";
    let original = "The quick brown fox jumps over the lazy dog";
    let expected = "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8";
    assert_eq!(hmac_sha256_hex(secret, original), expected);
}

