// Dumps the rust parse as JSON for fixture comparison against the upstream
// pipeline (lyric-dump). Usage: dump_lyric <lyric file> [translation file]
fn main() {
    let path = std::env::args().nth(1).expect("usage: dump_lyric <lyric file> [translation]");
    let extension = path.rsplit('.').next().unwrap_or("").to_owned();
    let content = std::fs::read_to_string(&path).unwrap();
    let translation = std::env::args().nth(2).map(|p| std::fs::read_to_string(p).unwrap()).unwrap_or_default();
    let lyrics = folia_lyrics::parse_file(&extension, &content, &translation);
    println!("{}", serde_json::to_string_pretty(&lyrics).unwrap());
}
