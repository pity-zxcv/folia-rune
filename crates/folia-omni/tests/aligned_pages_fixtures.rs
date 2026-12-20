use std::sync::{Arc, Mutex};

use folia_omni::{ALIGNED_PAGE_SIZE, ARTIST_SONGS_CAP, Page, read_aligned_pages};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/aligned-pages-fixture.json")).unwrap()
}

#[derive(Clone)]
struct Chunk {
    count: u32,
    has_more: bool,
    total: Option<u64>,
}

fn page_json(page: &Page<i32>) -> Value {
    let mut object = serde_json::Map::new();
    object.insert("items".to_owned(), json!(page.items));
    if let Some(total) = page.total {
        object.insert("total".to_owned(), json!(total));
    }
    object.insert("hasMore".to_owned(), json!(page.has_more));
    object.insert("nextOffset".to_owned(), json!(page.next_offset));
    Value::Object(object)
}

async fn run_case(chunks: Vec<Chunk>, limit: f64, offset: f64) -> Value {
    let state = Arc::new(Mutex::new((Vec::<Value>::new(), 0usize)));
    let reader_state = Arc::clone(&state);
    let read = move |request_limit: u32, request_offset: u32| {
        let chunks = chunks.clone();
        let state = Arc::clone(&reader_state);
        async move {
            let (count, has_more, total) = {
                let mut state = state.lock().unwrap();
                state.0.push(json!({"limit": request_limit, "offset": request_offset}));
                let index = state.1;
                state.1 += 1;
                let chunk = &chunks[index.min(chunks.len() - 1)];
                (chunk.count, chunk.has_more, chunk.total)
            };
            Page {
                items: (request_offset..request_offset + count).map(|value| value as i32).collect(),
                total,
                has_more,
                next_offset: request_offset + count,
            }
        }
    };
    let result = read_aligned_pages(read, limit, offset, ALIGNED_PAGE_SIZE).await;
    let calls = state.lock().unwrap().0.clone();
    json!({"calls": calls, "result": page_json(&result)})
}

fn chunk(count: u32, has_more: bool, total: Option<u64>) -> Chunk {
    Chunk { count, has_more, total }
}

#[tokio::test]
async fn aligned_pages_match_upstream_fixture() {
    let fixture = fixture();
    assert_eq!(ALIGNED_PAGE_SIZE, fixture["constants"]["alignedPageSize"].as_u64().unwrap() as u32);
    assert_eq!(ARTIST_SONGS_CAP, fixture["constants"]["artistSongsCap"].as_u64().unwrap() as u32);

    let cases = [
        ("single", vec![chunk(7, true, Some(99))], 40.0, 10.0),
        ("overshootAligned", vec![chunk(50, true, Some(500)), chunk(50, true, Some(500))], 80.0, 0.0),
        ("shortFinal", vec![chunk(30, false, Some(30))], 100.0, 0.0),
        ("emptyStops", vec![chunk(0, true, Some(500)), chunk(50, true, Some(500))], 100.0, 0.0),
        ("totalPersists", vec![chunk(50, true, Some(500)), chunk(50, false, None)], 100.0, 0.0),
        ("untrustedTotalDropped", vec![chunk(50, true, Some(100)), chunk(50, true, Some(100))], 100.0, 0.0),
        ("fractionalInputs", vec![chunk(20, false, Some(20))], 39.9, 10.9),
        ("exactEndHasMore", vec![chunk(50, true, Some(500)), chunk(50, true, Some(500))], 100.0, 0.0),
    ];
    for (name, chunks, limit, offset) in cases {
        assert_eq!(run_case(chunks, limit, offset).await, fixture["cases"][name], "{name}");
    }
}
