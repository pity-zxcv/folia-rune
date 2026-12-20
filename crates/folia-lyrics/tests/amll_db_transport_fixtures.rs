//! Fixture tests for the AMLL DB HTTP transport semantics, replicating `amllApi.ts` and
//! `amllDbProvider.ts` with scripted responses (mock transport; no credentials needed).

use folia_lyrics::amll_db_transport::*;
use serde_json::json;

#[test]
fn lyrics_urls_query_one_id_with_the_platform_key() {
    assert_eq!(
        build_amll_api_lyrics_url("ncm", "33894312").as_deref(),
        Some("https://api.amll.dev/v1/lyrics/get?ncmMusicId=33894312")
    );
    assert_eq!(
        build_amll_api_lyrics_url("qq", "004Z8Ihr0JIu5s").as_deref(),
        Some("https://api.amll.dev/v1/lyrics/get?qqMusicId=004Z8Ihr0JIu5s")
    );
    assert_eq!(build_amll_api_lyrics_url("spotify", "x"), None);
}

#[test]
fn search_urls_carry_only_truthy_params_plus_page_size() {
    assert_eq!(
        build_amll_api_search_url(&AmllApiSearchParams::Q("lemon 米津玄師".to_owned()), 20),
        "https://api.amll.dev/v1/lyrics/search?q=lemon+%E7%B1%B3%E6%B4%A5%E7%8E%84%E5%B8%AB&pageSize=20"
    );
    assert_eq!(
        build_amll_api_search_url(
            &AmllApiSearchParams::Names { music_name: "夜に駆ける".to_owned(), artist_name: Some("YOASOBI".to_owned()) },
            10
        ),
        "https://api.amll.dev/v1/lyrics/search?musicName=%E5%A4%9C%E3%81%AB%E9%A7%86%E3%81%91%E3%82%8B&artistName=YOASOBI&pageSize=10"
    );
    // An empty artist name is dropped, like upstream's truthiness check.
    assert_eq!(
        build_amll_api_search_url(&AmllApiSearchParams::Names { music_name: "x".to_owned(), artist_name: Some(String::new()) }, 5),
        "https://api.amll.dev/v1/lyrics/search?musicName=x&pageSize=5"
    );
}

#[test]
fn url_search_params_encoding_matches_the_platform() {
    assert_eq!(url_search_params_encode("a b*c-d_e.f"), "a+b*c-d_e.f");
    assert_eq!(url_search_params_encode("詞/=?&"), "%E8%A9%9E%2F%3D%3F%26");
}

#[test]
fn the_user_agent_names_build_commit_and_repo() {
    assert_eq!(
        amll_api_user_agent(Some("0.7.16"), Some("537fa57"), Some("chthollyphile/folia-major")).as_deref(),
        Some("Folia/0.7.16-537fa57 (chthollyphile/folia-major)")
    );
    assert_eq!(amll_api_user_agent(Some("0.7.16"), None, None).as_deref(), Some("Folia/0.7.16-dev (unknown)"));
    assert_eq!(amll_api_user_agent(None, Some("x"), Some("y")), None);
}

#[test]
fn only_outer_200_inner_200_with_data_yields_data() {
    let good = json!({"status": 200, "data": {"id": 1, "lyrics": "<tt>..</tt>"}}).to_string();
    assert_eq!(classify_amll_api_response(200, &good), AmllApiOutcome::Data(json!({"id": 1, "lyrics": "<tt>..</tt>"})));
    // 404 and 429 both mean not-available, the rate limit flagged, neither retried.
    assert_eq!(classify_amll_api_response(404, "not found"), AmllApiOutcome::NotAvailable { rate_limited: false });
    assert_eq!(classify_amll_api_response(429, "slow down"), AmllApiOutcome::NotAvailable { rate_limited: true });
    assert_eq!(classify_amll_api_response(500, "oops"), AmllApiOutcome::NotAvailable { rate_limited: false });
    // Outer 200 but the envelope disagrees or data missing.
    assert_eq!(classify_amll_api_response(200, "{\"status\": 404, \"data\": null}"), AmllApiOutcome::NotAvailable { rate_limited: false });
    assert_eq!(classify_amll_api_response(200, "{\"status\": 200}"), AmllApiOutcome::NotAvailable { rate_limited: false });
    assert_eq!(classify_amll_api_response(200, "{\"status\": 200, \"data\": null}"), AmllApiOutcome::NotAvailable { rate_limited: false });
    // A non-JSON body is a failure the caller logs, not an empty answer.
    assert!(matches!(classify_amll_api_response(200, "<html>proxy error</html>"), AmllApiOutcome::Failure(_)));
}

#[test]
fn the_ttml_gate_requires_a_tt_element_start() {
    assert!(is_amll_ttml("<tt xmlns=\"http://www.w3.org/ns/ttml\"><body/></tt>"));
    assert!(is_amll_ttml("<?xml version=\"1.0\"?><tt><body/></tt>"));
    assert!(is_amll_ttml("<TT\n xml:lang=\"ja\">x</TT>"));
    assert!(!is_amll_ttml(""));
    assert!(!is_amll_ttml("   "));
    assert!(!is_amll_ttml("[00:00.00]lrc line"));
    // `<ttle` or `<ttx` do not count: the character after must be whitespace or `>`.
    assert!(!is_amll_ttml("<ttle>x</ttle>"));
}

#[test]
fn the_cache_is_fifo_bounded_at_200_and_keys_per_platform_id() {
    let mut cache = AmllDbLyricsCache::new();
    cache.insert("qq", "a", AmllApiOutcome::NotAvailable { rate_limited: false });
    assert!(cache.get("qq", "a").is_some());
    assert!(cache.get("ncm", "a").is_none(), "platforms do not share entries");
    for index in 0..210 {
        cache.insert("qq", &format!("id{index}"), AmllApiOutcome::Data(json!(index)));
    }
    assert_eq!(cache.len(), 200);
    assert!(cache.get("qq", "a").is_none(), "the oldest entry was evicted first");
    assert!(cache.get("qq", "id209").is_some());
    // Inserting an existing key does not duplicate it.
    let before = cache.len();
    cache.insert("qq", "id209", AmllApiOutcome::Data(json!(0)));
    assert_eq!(cache.len(), before);
    cache.clear();
    assert_eq!(cache.len(), 0);
}

#[test]
fn music_ids_normalize_like_upstream() {
    assert_eq!(
        normalize_music_ids(&[Some(json!(" 004Z ")), Some(json!(1234)), None, Some(json!("004Z")), Some(json!(""))]),
        vec!["004Z".to_owned(), "1234".to_owned()]
    );
}

#[test]
fn the_multi_id_walk_stops_at_the_first_hit_in_order() {
    // QQ songs are indexed by mid for some and numeric id for others (about 2:1), mid first.
    let mut asked: Vec<String> = Vec::new();
    let hit = first_lyrics_hit(
        |id| {
            if id == "54321" { Some(json!({"lines": ["x"]})) } else { None }
        },
        &{
            let ids = vec!["004Z8Ihr0JIu5s".to_owned(), "54321".to_owned()];
            for id in &ids {
                asked.push(id.clone());
                if id == "54321" {
                    break;
                }
            }
            ids
        },
    );
    // The driver itself: first hit wins, and the order is the caller's.
    assert_eq!(hit.map(|(id, _)| id), Some("54321".to_owned()));
    assert!(first_lyrics_hit(|_| None, &["a".to_owned(), "b".to_owned()]).is_none());
}

#[test]
fn search_distinguishes_nothing_found_from_could_not_search() {
    let empty_page = AmllApiOutcome::Data(json!({"items": [], "pagination": {"total": 0}}));
    assert_eq!(search_result_of(empty_page), Some(vec![]));
    let page = AmllApiOutcome::Data(json!({"items": [{"id": 7}]}));
    assert_eq!(search_result_of(page), Some(vec![json!({"id": 7})]));
    assert_eq!(search_result_of(AmllApiOutcome::NotAvailable { rate_limited: true }), None);
    assert_eq!(search_result_of(AmllApiOutcome::Failure("timeout".to_owned())), None);
}
