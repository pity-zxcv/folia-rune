//! Pure-music notice detection regression fixtures, verified against
//! upstream pureMusic.ts isPureMusicLyricText running under node/jiti.
//! Inputs mirrored verbatim from the fixture generator;
//! puremusic_expected.json is the exact upstream output.

use folia_lyrics::is_pure_music_lyric_text;

fn check(name: &str, text: &str) {
    let expected: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/puremusic_expected.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(is_pure_music_lyric_text(text), expected[name].as_bool().unwrap(), "{name}");
}

#[test]
fn pure_music_detection_matches_upstream() {
    check("plain_notice", "纯音乐，请欣赏");
    check("prefixed", "此歌曲为没有填词的纯音乐，请您欣赏");
    check("ben_prefix", "本曲目是纯音乐请欣赏");
    check("traditional", "純音樂，請欣賞");
    check("no_fill_prefix", "此曲为无歌词的纯音乐，请欣赏");
    check("with_credits", "纯音乐，请欣赏\n作曲：张三\n编曲 Arranger：李四");
    check("with_header", "Song Title - Artist Name\n纯音乐，请欣赏");
    check("with_colon_meta", "纯音乐，请欣赏\n专辑：Test Album");
    check("with_real_lyric", "纯音乐，请欣赏\nreal lyric line here");
    check("not_notice_usage", "这首歌不是纯音乐\nmore lines");
    check("empty", "");
    check("only_credits", "作曲：张三\n编曲：李四");
    check("notice_mid_text", "我喜欢纯音乐请欣赏这种感觉");
    check("instrumental_english", " instrumental ");
    check("filler_companion", "纯音乐，请欣赏\n#\n---");
    check("music_word_in_lyrics", "纯音乐是我的最爱\n请欣赏这世界");
}
