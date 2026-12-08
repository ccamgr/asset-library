use super::*;

pub(super) fn product_url_key(value: &str) -> Option<String> {
    if let Some(id) = commands::booth_product_id(value) {
        return Some(format!("booth:{id}"));
    }
    let mut url = reqwest::Url::parse(value.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    url.set_fragment(None);
    Some(url.to_string().trim_end_matches('/').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn booth_variants_share_a_product_key() {
        for url in [
            "https://booth.pm/ja/items/8962830",
            "https://booth.pm/ko/items/8962830?ref=search",
            "https://komado.booth.pm/items/8962830.json",
        ] {
            assert_eq!(product_url_key(url).as_deref(), Some("booth:8962830"));
        }
    }

    #[test]
    fn other_shops_use_their_full_url() {
        assert_eq!(
            product_url_key("https://example.com/items/123#details").as_deref(),
            Some("https://example.com/items/123")
        );
        assert_ne!(
            product_url_key("https://example.com/items/123"),
            product_url_key("https://example.com/items/456")
        );
        assert_eq!(product_url_key("file:///items/123"), None);
    }
}
