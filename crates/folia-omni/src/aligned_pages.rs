use std::future::Future;

use crate::Page;

pub const ALIGNED_PAGE_SIZE: u32 = 50;
pub const ARTIST_SONGS_CAP: u32 = 10000;

/// Read `[offset, offset + limit)` in fixed-size aligned chunks. Inputs are floating-point to preserve
/// upstream's `Math.max/Math.floor` normalization at the API boundary; production callers pass integers.
pub async fn read_aligned_pages<T, F, Fut>(mut read: F, limit: f64, offset: f64, page_size: u32) -> Page<T>
where
    F: FnMut(u32, u32) -> Fut,
    Fut: Future<Output = Page<T>>,
{
    let start = offset.floor().max(0.0) as u32;
    let limit = limit.floor().max(1.0) as u32;
    if limit <= page_size {
        return read(limit, start).await;
    }

    let end = start.saturating_add(limit);
    let mut items = Vec::new();
    let mut cursor = start;
    let mut has_more = true;
    let mut total = None;
    while has_more && cursor < end {
        let chunk = read(page_size, cursor).await;
        let count = chunk.items.len() as u32;
        items.extend(chunk.items);
        if chunk.total.is_some() {
            total = chunk.total;
        }
        has_more = chunk.has_more;
        if count == 0 {
            break;
        }
        cursor = if has_more { cursor.saturating_add(page_size) } else { cursor.saturating_add(count) };
    }
    if total.is_some_and(|total| has_more && total <= u64::from(cursor)) {
        total = None;
    }
    Page { items, total, has_more, next_offset: cursor }
}

/// The fallible twin: upstream's aligned read propagates the provider's failure — the whole
/// read throws what the page read threw, first failure ending the walk.
pub async fn try_read_aligned_pages<T, E, F, Fut>(mut read: F, limit: f64, offset: f64, page_size: u32) -> Result<Page<T>, E>
where
    F: FnMut(u32, u32) -> Fut,
    Fut: Future<Output = Result<Page<T>, E>>,
{
    let start = offset.floor().max(0.0) as u32;
    let limit = limit.floor().max(1.0) as u32;
    if limit <= page_size {
        return read(limit, start).await;
    }

    let end = start.saturating_add(limit);
    let mut items = Vec::new();
    let mut cursor = start;
    let mut has_more = true;
    let mut total = None;
    while has_more && cursor < end {
        let chunk = read(page_size, cursor).await?;
        let count = chunk.items.len() as u32;
        items.extend(chunk.items);
        if chunk.total.is_some() {
            total = chunk.total;
        }
        has_more = chunk.has_more;
        if count == 0 {
            break;
        }
        cursor = if has_more { cursor.saturating_add(page_size) } else { cursor.saturating_add(count) };
    }
    if total.is_some_and(|total| has_more && total <= u64::from(cursor)) {
        total = None;
    }
    Ok(Page { items, total, has_more, next_offset: cursor })
}
