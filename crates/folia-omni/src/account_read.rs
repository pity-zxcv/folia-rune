use serde_json::{Value,json};

pub const HOME_WAIT_MS:u64=5_000;
pub const WHO_WAIT_MS:u64=60_000;
pub const WHO_RETRY_MAX_MS:u64=60_000;
pub const PLAYLIST_PAGE_SIZE:u64=50;
pub const PLAYLIST_OFFSET_LIMIT:u64=1000;

/// Home-entry retry wait after who-is-signed-in failures: five seconds, doubling, capped at one minute.
pub fn who_retry_wait_ms(who_unknown_times:u64)->u64{
    let exponent=who_unknown_times.saturating_sub(1).min(63);
    (HOME_WAIT_MS.saturating_mul(1u64<<exponent)).min(WHO_RETRY_MAX_MS)
}

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct AccountReadTiming{
    pub whole_under_way:bool,
    pub playlists_alone:u64,
    pub playlists_began_at:Option<u64>,
    pub who_unknown_at:Option<u64>,
    pub who_unknown_times:u64,
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum HomeReadDecision{ReadWhole,ReadPlaylists,NotAsked}

pub fn decide_home_read(has_auth:bool,user_shown:bool,timing:AccountReadTiming,now:u64)->HomeReadDecision{
    if has_auth&&!user_shown{
        if let Some(unknown_at)=timing.who_unknown_at{
            let wait=who_retry_wait_ms(timing.who_unknown_times);
            if !timing.whole_under_way&&now.saturating_sub(unknown_at)<=wait{return HomeReadDecision::NotAsked}
            return HomeReadDecision::ReadWhole;
        }
    }
    if !has_auth||!user_shown||timing.whole_under_way||timing.playlists_alone>0{return HomeReadDecision::NotAsked}
    if timing.playlists_began_at.is_some_and(|began|now.saturating_sub(began)<=HOME_WAIT_MS){return HomeReadDecision::NotAsked}
    HomeReadDecision::ReadPlaylists
}

/// The loop condition of `playlistsOf` after one page. `nextOffset` must advance; a never-ending list stops at 1000.
pub fn playlist_page_continues(offset:u64,has_more:bool,next_offset:u64)->bool{
    has_more&&next_offset>offset&&next_offset<PLAYLIST_OFFSET_LIMIT
}

pub fn first_playlist_page()->(u64,u64){(PLAYLIST_PAGE_SIZE,0)}
pub fn next_playlist_page(next_offset:u64)->(u64,u64){(PLAYLIST_PAGE_SIZE,next_offset)}

/// The store patch left when who/playlists could not be read: a shown account stays authenticated, otherwise error.
pub fn account_read_failed_patch(user_shown:bool,message:&str)->Value{
    json!({
        "status":if user_shown{"authenticated"}else{"error"},
        "error":message,
        "hydration":"ready",
        "freshness":"error",
    })
}

pub fn liked_read_join_result(alike:bool,begun_before:bool)->bool{alike&&!begun_before}
