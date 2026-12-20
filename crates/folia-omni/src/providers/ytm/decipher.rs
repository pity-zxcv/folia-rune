// YouTube's player-JavaScript stream ciphers, executed in a small QuickJS sandbox.
//
// The player does not expose the n/signature transformations as convenient little functions any
// more: both are side effects of its URL object. yt-dlp's current solver uses the same shape —
// construct the player's URL object for a canonical watch URL, set the challenges, then force the
// object's first public method. The sandbox below therefore extracts the three-argument URL
// constructor next to the player's literal `set("alr", "yes")` probe, exports a tiny harness from
// inside the player closure, and evaluates the player once per player version. QuickJS itself has
// no file, network or host object access; the browser names the script expects are inert objects.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use rquickjs::{Context, Runtime, context::EvalOptions};

const IFRAME_API: &str = "https://www.youtube.com/iframe_api";
const PLAYER_URL_TTL: Duration = Duration::from_secs(60 * 60);
const FAILURE_TTL: Duration = Duration::from_secs(10 * 60);
const FETCH_TIMEOUT: Duration = Duration::from_secs(12);
const INIT_TIMEOUT: Duration = Duration::from_millis(2500);
const SOLVE_TIMEOUT: Duration = Duration::from_millis(250);
const MAX_PLAYER_BYTES: usize = 6 * 1024 * 1024;
const MAX_PLAYER_SOURCE_CHARS: usize = 8 * 1024 * 1024;
const MAX_CHALLENGE_CHARS: usize = 4096;
const MAX_SOLVERS: usize = 2;
const SANDBOX_MEMORY_BYTES: usize = 128 * 1024 * 1024;
const SANDBOX_STACK_BYTES: usize = 1024 * 1024;

/// One solved pair. Either half can be absent when it was not asked for or YouTube did not answer it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Solution {
    pub sig: Option<String>,
    pub n: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DecipherError(String);

impl DecipherError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for DecipherError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DecipherError {}

/// Player solver cache owned by the YouTube provider. Player JavaScript is kept only in memory:
/// it is several megabytes of untrusted code, YouTube rotates it often, and a process-lifetime
/// cache is what matters for playback (successive songs must not refetch or recompile it).
pub(crate) struct Decipherer {
    http: reqwest::Client,
    cache: tokio::sync::Mutex<Cache>,
}

#[derive(Default)]
struct Cache {
    player_url: Option<(String, Instant)>,
    failures: HashMap<String, (Instant, String)>,
    solvers: HashMap<String, SolverHandle>,
    solver_order: VecDeque<String>,
}

impl Decipherer {
    pub fn new(http: reqwest::Client) -> Self {
        Self { http, cache: tokio::sync::Mutex::new(Cache::default()) }
    }

    /// Solve the signature and/or n challenge with the current player. Input and output sizes are
    /// capped before they cross either the QuickJS or URL boundary.
    pub async fn solve(&self, sig: Option<&str>, n: Option<&str>) -> Result<Solution, DecipherError> {
        if sig.is_none() && n.is_none() {
            return Ok(Solution::default());
        }
        for challenge in [sig, n].into_iter().flatten() {
            if challenge.chars().count() > MAX_CHALLENGE_CHARS {
                return Err(DecipherError::new("YouTube stream challenge is oversized"));
            }
        }
        let solver = self.solver().await?;
        let key = solver.key.clone();
        let result = solver.solve(sig, n).await;
        if result.is_err() {
            // A timeout or memory exception can leave QuickJS in an unknown state, and a dead worker
            // must never become a permanent cache hit. Replacing it at the next request is cheap
            // compared with a track failing forever.
            let mut cache = self.cache.lock().await;
            cache.solvers.remove(&key);
            cache.solver_order.retain(|kept| kept != &key);
        }
        result
    }

    async fn solver(&self) -> Result<SolverHandle, DecipherError> {
        let mut cache = self.cache.lock().await;
        let player_url = self.player_url(&mut cache).await?;
        let key = player_key(&player_url).ok_or_else(|| DecipherError::new("YouTube player URL has no player id"))?;
        if let Some(solver) = cache.solvers.get(&key) {
            return Ok(solver.clone());
        }
        if let Some((when, message)) = cache.failures.get(&key) {
            if when.elapsed() < FAILURE_TTL {
                return Err(DecipherError::new(format!("YouTube player solver is cooling down: {message}")));
            }
        }

        let prepared = match self.download_player(&player_url).await.and_then(|source| prepare_player_js(&source)) {
            Ok(prepared) => prepared,
            Err(err) => {
                cache.failures.insert(key.clone(), (Instant::now(), err.to_string()));
                return Err(err);
            }
        };
        let key_owned = key.to_owned();
        let started = tokio::task::spawn_blocking(move || SolverHandle::start(key_owned, prepared)).await;
        let solver = match started {
            Ok(Ok(solver)) => solver,
            Ok(Err(err)) => {
                cache.failures.insert(key.clone(), (Instant::now(), err.to_string()));
                return Err(err);
            }
            Err(_) => {
                let err = DecipherError::new("YouTube player sandbox worker panicked");
                cache.failures.insert(key.clone(), (Instant::now(), err.to_string()));
                return Err(err);
            }
        };
        cache.solvers.insert(key.clone(), solver.clone());
        cache.solver_order.retain(|kept| kept != &key);
        cache.solver_order.push_back(key.clone());
        while cache.solver_order.len() > MAX_SOLVERS {
            if let Some(old) = cache.solver_order.pop_front() {
                cache.solvers.remove(&old);
            }
        }
        Ok(solver)
    }

    /// The current player id comes from YouTube's iframe API. It names the widget variant there,
    /// but the id itself is the player version; the main `base.js` variant is the cipher reference
    /// yt-dlp uses as well.
    async fn player_url(&self, cache: &mut Cache) -> Result<String, DecipherError> {
        if let Some((url, when)) = &cache.player_url {
            if when.elapsed() < PLAYER_URL_TTL {
                return Ok(url.clone());
            }
        }
        if let Some((when, message)) = cache.failures.get("iframe-api") {
            if when.elapsed() < FAILURE_TTL {
                return Err(DecipherError::new(format!("YouTube player discovery is cooling down: {message}")));
            }
        }
        let result = async {
            let response = tokio::time::timeout(FETCH_TIMEOUT, self.http.get(IFRAME_API).send())
                .await
                .map_err(|_| DecipherError::new("YouTube player discovery timed out"))?
                .map_err(|err| DecipherError::new(format!("YouTube player discovery failed: {err}")))?;
            let response = response
                .error_for_status()
                .map_err(|err| DecipherError::new(format!("YouTube player discovery failed: {err}")))?;
            let text = tokio::time::timeout(FETCH_TIMEOUT, response.text())
                .await
                .map_err(|_| DecipherError::new("YouTube player discovery timed out"))?
                .map_err(|err| DecipherError::new(format!("YouTube player discovery failed: {err}")))?;
            let id = extract_player_id(&text)
                .ok_or_else(|| DecipherError::new("YouTube player id was not in the iframe API"))?;
            Ok::<_, DecipherError>(format!("https://www.youtube.com/s/player/{id}/player_ias.vflset/en_US/base.js"))
        }
        .await;
        match result {
            Ok(url) => {
                cache.player_url = Some((url.clone(), Instant::now()));
                cache.failures.remove("iframe-api");
                Ok(url)
            }
            Err(err) => {
                cache.failures.insert("iframe-api".to_owned(), (Instant::now(), err.to_string()));
                Err(err)
            }
        }
    }

    async fn download_player(&self, url: &str) -> Result<String, DecipherError> {
        let response = tokio::time::timeout(FETCH_TIMEOUT, self.http.get(url).send())
            .await
            .map_err(|_| DecipherError::new("YouTube player download timed out"))?
            .map_err(|err| DecipherError::new(format!("YouTube player download failed: {err}")))?;
        let mut response = response
            .error_for_status()
            .map_err(|err| DecipherError::new(format!("YouTube player download failed: {err}")))?;
        let mut bytes = Vec::new();
        loop {
            let chunk = tokio::time::timeout(FETCH_TIMEOUT, response.chunk())
                .await
                .map_err(|_| DecipherError::new("YouTube player download timed out"))?
                .map_err(|err| DecipherError::new(format!("YouTube player download failed: {err}")))?;
            let Some(chunk) = chunk else { break };
            if bytes.len().saturating_add(chunk.len()) > MAX_PLAYER_BYTES {
                return Err(DecipherError::new("YouTube player JavaScript exceeds the sandbox size limit"));
            }
            bytes.extend_from_slice(&chunk);
        }
        let source =
            String::from_utf8(bytes).map_err(|_| DecipherError::new("YouTube player JavaScript is not UTF-8"))?;
        if source.chars().count() > MAX_PLAYER_SOURCE_CHARS {
            return Err(DecipherError::new("YouTube player JavaScript exceeds the sandbox size limit"));
        }
        Ok(source)
    }
}

fn extract_player_id(player_reference: &str) -> Option<String> {
    // iframe_api is JavaScript, where every solidus in the URL is escaped as `\/`.
    let normalized = player_reference.replace(r"\/", "/");
    let marker = "/s/player/";
    let start = normalized.find(marker)? + marker.len();
    let id: String = normalized[start..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    (id.len() >= 8).then_some(id)
}

fn player_key(player_url: &str) -> Option<String> {
    extract_player_id(player_url)
}

#[derive(Clone)]
struct SolverHandle {
    key: String,
    sender: mpsc::SyncSender<Job>,
}

struct Job {
    sig: Option<String>,
    n: Option<String>,
    reply: tokio::sync::oneshot::Sender<Result<Solution, DecipherError>>,
}

impl SolverHandle {
    fn start(key: String, source: String) -> Result<Self, DecipherError> {
        let (sender, receiver) = mpsc::sync_channel(8);
        let (initialized, ready) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("folia-yt-cipher".to_owned())
            .spawn(move || solver_worker(receiver, initialized, source))
            .map_err(|err| DecipherError::new(format!("YouTube player sandbox thread failed: {err}")))?;
        match ready.recv_timeout(INIT_TIMEOUT + Duration::from_secs(1)) {
            Ok(result) => result?,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                return Err(DecipherError::new("YouTube player sandbox initialization timed out"));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(DecipherError::new("YouTube player sandbox stopped"));
            }
        }
        Ok(Self { key, sender })
    }

    async fn solve(&self, sig: Option<&str>, n: Option<&str>) -> Result<Solution, DecipherError> {
        let (reply, receiver) = tokio::sync::oneshot::channel();
        let job = Job { sig: sig.map(str::to_owned), n: n.map(str::to_owned), reply };
        self.sender.try_send(job).map_err(|err| match err {
            mpsc::TrySendError::Full(_) => DecipherError::new("YouTube player sandbox is busy"),
            mpsc::TrySendError::Disconnected(_) => DecipherError::new("YouTube player sandbox stopped"),
        })?;
        tokio::time::timeout(SOLVE_TIMEOUT + Duration::from_millis(500), receiver)
            .await
            .map_err(|_| DecipherError::new("YouTube player solver timed out"))?
            .map_err(|_| DecipherError::new("YouTube player sandbox stopped"))?
    }
}

fn solver_worker(
    receiver: mpsc::Receiver<Job>,
    initialized: mpsc::SyncSender<Result<(), DecipherError>>,
    source: String,
) {
    let mut engine = match Engine::new() {
        Ok(engine) => engine,
        Err(err) => {
            let _ = initialized.send(Err(err));
            return;
        }
    };
    if let Err(err) = engine.evaluate(&source, INIT_TIMEOUT) {
        let _ = initialized.send(Err(err));
        return;
    }
    if initialized.send(Ok(())).is_err() {
        return;
    }
    while let Ok(job) = receiver.recv() {
        let result = engine.solve(&job.sig, &job.n);
        let fatal = matches!(&result, Err(err) if err.0.contains("timed out") || err.0.contains("memory"));
        let _ = job.reply.send(result);
        if fatal {
            break;
        }
    }
}

struct Engine {
    runtime: Runtime,
    context: Context,
    origin: Instant,
    deadline: Arc<AtomicU64>,
}

impl Engine {
    fn new() -> Result<Self, DecipherError> {
        let runtime =
            Runtime::new().map_err(|_| DecipherError::new("YouTube player sandbox memory allocation failed"))?;
        runtime.set_memory_limit(SANDBOX_MEMORY_BYTES);
        runtime.set_max_stack_size(SANDBOX_STACK_BYTES);
        let origin = Instant::now();
        let deadline = Arc::new(AtomicU64::new(INIT_TIMEOUT.as_millis() as u64));
        let interrupt = deadline.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || {
            origin.elapsed().as_millis() as u64 >= interrupt.load(Ordering::Relaxed)
        })));
        let context = Context::full(&runtime)
            .map_err(|_| DecipherError::new("YouTube player sandbox memory allocation failed"))?;
        Ok(Self { runtime, context, origin, deadline })
    }

    fn set_deadline(&self, duration: Duration) {
        self.deadline.store((self.origin.elapsed() + duration).as_millis() as u64, Ordering::Relaxed);
    }

    fn evaluate(&mut self, source: &str, timeout: Duration) -> Result<(), DecipherError> {
        self.set_deadline(timeout);
        let result = self
            .context
            .with(|ctx| ctx.eval_with_options::<(), _>(source, sloppy_options()).map_err(|err| js_error(&ctx, err)));
        if self.origin.elapsed() >= timeout {
            return Err(DecipherError::new("YouTube player initialization timed out"));
        }
        result?;
        self.pump_pending_jobs()
    }

    fn pump_pending_jobs(&mut self) -> Result<(), DecipherError> {
        for _ in 0..64 {
            match self.runtime.execute_pending_job() {
                Ok(false) => return Ok(()),
                Ok(true) => {}
                Err(err) => return Err(err.0.with(|ctx| js_error(&ctx, rquickjs::Error::Exception))),
            }
        }
        Ok(())
    }

    fn solve(&mut self, sig: &Option<String>, n: &Option<String>) -> Result<Solution, DecipherError> {
        self.set_deadline(SOLVE_TIMEOUT);
        let sig = js_argument(sig.as_deref());
        let n = js_argument(n.as_deref());
        let call = format!("_yt_player.__foliaSolve({sig},{n})");
        let result = self
            .context
            .with(|ctx| ctx.eval_with_options::<String, _>(call, sloppy_options()).map_err(|err| js_error(&ctx, err)));
        if self.origin.elapsed().as_millis() as u64 >= self.deadline.load(Ordering::Relaxed) {
            return Err(DecipherError::new("YouTube player solver timed out"));
        }
        let json = result?;
        self.pump_pending_jobs()?;
        let value: serde_json::Value = serde_json::from_str(&json)
            .map_err(|_| DecipherError::new("YouTube player solver returned invalid data"))?;
        let solution = Solution {
            sig: value.get("sig").and_then(serde_json::Value::as_str).map(str::to_owned),
            n: value.get("n").and_then(serde_json::Value::as_str).map(str::to_owned),
        };
        for solved in [&solution.sig, &solution.n].into_iter().flatten() {
            if solved.chars().count() > MAX_CHALLENGE_CHARS {
                return Err(DecipherError::new("YouTube player solver answer is oversized"));
            }
        }
        Ok(solution)
    }
}

fn sloppy_options() -> EvalOptions {
    let mut options = EvalOptions::default();
    options.strict = false;
    options
}

fn js_error(ctx: &rquickjs::Ctx<'_>, error: rquickjs::Error) -> DecipherError {
    if matches!(error, rquickjs::Error::Allocation) {
        return DecipherError::new("YouTube player sandbox memory limit reached");
    }
    let value = ctx.catch();
    let exception = value.as_exception();
    let message = exception.and_then(|e| e.message()).unwrap_or_default();
    if message.contains("out of memory") {
        DecipherError::new("YouTube player sandbox memory limit reached")
    } else if message.contains("interrupted") {
        DecipherError::new("YouTube player JavaScript timed out")
    } else {
        let stack = exception.and_then(|e| e.stack()).unwrap_or_default();
        let location = stack.lines().nth(1).unwrap_or_default();
        DecipherError::new(format!("YouTube player JavaScript failed: {message} {location}"))
    }
}

fn js_argument(value: Option<&str>) -> String {
    match value {
        Some(value) => serde_json::to_string(value).unwrap_or_else(|_| "undefined".to_owned()),
        None => "undefined".to_owned(),
    }
}

/// Insert the export harness immediately after the player URL constructor. The constructor is
/// identified structurally, not by its minified name: it is the three-argument function which sets
/// `alr=yes` before treating the third argument as the encrypted signature.
fn prepare_player_js(source: &str) -> Result<String, DecipherError> {
    let solver = solver_constructor(source)
        .ok_or_else(|| DecipherError::new("YouTube player URL cipher constructor was not found"))?;
    let harness = HARNESS_TEMPLATE.replace("__FOLIA_SOLVER__", &solver.expression);
    let mut prepared = String::with_capacity(source.len() + harness.len() + BROWSER_STUBS.len());
    prepared.push_str(BROWSER_STUBS);
    prepared.push(';');
    prepared.push_str(&source[..solver.insert_at]);
    prepared.push_str(&harness);
    prepared.push_str(&source[solver.insert_at..]);
    Ok(prepared)
}

struct SolverConstructor {
    expression: String,
    insert_at: usize,
}

fn solver_constructor(source: &str) -> Option<SolverConstructor> {
    let pattern = regex::Regex::new(
        r#"(?:(?:function\s+(?P<decl>[A-Za-z0-9_$]+))|(?P<assign>[A-Za-z0-9_$.]+)\s*=\s*function)\s*\(\s*[A-Za-z0-9_$]+\s*,\s*[A-Za-z0-9_$]+\s*,\s*[A-Za-z0-9_$]+\s*\)\s*\{[^{}]{0,500}?\.set\(\s*["']alr["']\s*,\s*["']yes["']\s*\)"#,
    )
    .ok()?;
    for capture in pattern.captures_iter(source) {
        let whole = capture.get(0)?;
        let expression = capture.name("decl").or_else(|| capture.name("assign"))?.as_str();
        let relative_open = source[whole.start()..whole.end()].find('{')?;
        let open = whole.start() + relative_open;
        let close = matching_brace(source, open)?;
        let mut insert_at = close + 1;
        if source.as_bytes().get(insert_at) == Some(&b';') {
            insert_at += 1;
        }
        return Some(SolverConstructor { expression: expression.to_owned(), insert_at });
    }
    None
}

/// Match one JavaScript brace pair enough for the small constructor body: strings, template
/// strings and comments are skipped. The constructor itself is a flat minified function, so the
/// regex/division ambiguity of a full JavaScript lexer never arises here.
fn matching_brace(source: &str, open: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    if bytes.get(open) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut index = open;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut line_comment = false;
    let mut block_comment = false;
    while index < bytes.len() {
        let byte = bytes[index];
        let next = bytes.get(index + 1).copied();
        if line_comment {
            if byte == b'\n' || byte == b'\r' {
                line_comment = false;
            }
        } else if block_comment {
            if byte == b'*' && next == Some(b'/') {
                block_comment = false;
                index += 1;
            }
        } else if let Some(active_quote) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == active_quote {
                quote = None;
            }
        } else if byte == b'/' && next == Some(b'/') {
            line_comment = true;
            index += 1;
        } else if byte == b'/' && next == Some(b'*') {
            block_comment = true;
            index += 1;
        } else if matches!(byte, b'\'' | b'"' | b'`') {
            quote = Some(byte);
        } else if byte == b'{' {
            depth += 1;
        } else if byte == b'}' {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(index);
            }
        }
        index += 1;
    }
    None
}

const HARNESS_TEMPLATE: &str = r#";var __foliaTarget=(typeof g!=="undefined")?g:(typeof _yt_player!=="undefined"?_yt_player:this);
__foliaTarget.__foliaSolve=function(sig,n){
 var stage="construct";
 try {
  var url=(__FOLIA_SOLVER__)("https://youtube.com/watch?v=yt-dlp-wins","s",sig?encodeURIComponent(sig):undefined);
  stage="validate";
  if(!url||typeof url.set!=="function"||typeof url.get!=="function"){throw new Error("YouTube URL solver was not created")}
  stage="set-n";
  url.set("n",n);
  stage="inspect";
  var proto=Object.getPrototypeOf(url)||{};
  var keys=Object.keys(proto).concat(Object.getOwnPropertyNames(proto));
  stage="invoke";
  for(var keyIndex=0;keyIndex<keys.length;keyIndex++){var key=keys[keyIndex];
   if(key!=="constructor"&&key!=="set"&&key!=="get"&&key!=="clone"&&typeof url[key]==="function"){url[key]();break}}
  stage="read";
  var solvedSig=url.get("s");
  return JSON.stringify({sig:solvedSig?decodeURIComponent(solvedSig):null,n:url.get("n")||null})
 } catch(error) {
  throw new Error("YouTube solver "+stage+": "+(error&&error.stack?error.stack:(error&&error.message?error.message:String(error))))
 }
};"#;

const BROWSER_STUBS: &str = r#"
if (typeof globalThis.XMLHttpRequest === "undefined") { globalThis.XMLHttpRequest = function() {}; }
if (typeof globalThis.document === "undefined") { globalThis.document = Object.create(null); }
if (typeof globalThis.navigator === "undefined") { globalThis.navigator = Object.create(null); }
if (typeof globalThis.self === "undefined") { globalThis.self = globalThis; }
if (typeof globalThis.window === "undefined") { globalThis.window = globalThis; }
if (typeof globalThis.location === "undefined") {
 globalThis.location = {
  hash: "", host: "www.youtube.com", hostname: "www.youtube.com",
  href: "https://www.youtube.com/watch?v=yt-dlp-wins", origin: "https://www.youtube.com",
  password: "", pathname: "/watch", port: "", protocol: "https:", search: "", username: ""
 };
}
globalThis.window.location = globalThis.location;
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_ids_come_only_from_the_player_path() {
        let iframe = r#"var scriptUrl='https:\/\/www.youtube.com\/s\/player\/05692067\/www-widgetapi.vflset\/www-widgetapi.js';"#;
        assert_eq!(
            extract_player_id(iframe).as_deref(),
            Some("05692067"),
            "iframe_api escapes its URL solidus characters"
        );
        assert_eq!(
            extract_player_id("https://www.youtube.com/s/player/05692067/player_ias.vflset/en_US/base.js"),
            Some("05692067".to_owned())
        );
        assert_eq!(extract_player_id("https://example.com/s/player/zzzzzzzz/base.js"), None);
    }

    #[test]
    fn modern_url_solver_is_found_and_harness_is_inserted_inside_the_closure() {
        let source = "var _yt_player={};(function(g){x();aQ=function(a,b,c){b=b===void 0?\"\":b;c=c===void 0?\"\":c;a=new g.Ca(a,!0);a.set(\"alr\",\"yes\");return a};y();})(_yt_player);";
        let prepared = prepare_player_js(source).unwrap();
        let solver = prepared.find("__foliaSolve").unwrap();
        let constructor = prepared.find("aQ=function").unwrap();
        let tail = prepared.find("y();").unwrap();
        assert!(constructor < solver && solver < tail);
        assert!(prepared.contains("url=(aQ)(\"https://youtube.com/watch"));
        assert!(prepared.starts_with("\nif (typeof globalThis.XMLHttpRequest"));
    }

    #[test]
    fn braces_inside_strings_and_comments_do_not_end_the_constructor() {
        let source = "var _yt_player={};(function(g){aQ=function(a,b,c){b=b==0?\"\":b;c=c==0?\"\":c;a=new g.Ca(a,!0);a.set(\"alr\",\"yes\");/*}*/c=\"}\";return a};})(_yt_player);";
        let found = solver_constructor(source).unwrap();
        assert_eq!(found.expression, "aQ");
        assert_eq!(&source[found.insert_at..], "})(_yt_player);");
    }

    /// A real YouTube 05692067 `base.js`, gzip-compressed. The player's URL methods are attached
    /// far away from the cipher constructor, so a small hand-cut excerpt is not faithful enough.
    /// The file is YouTube's code and is not redistributed in this repository: set
    /// `FOLIA_YTM_PLAYER_FIXTURE` to a local copy of `base-05692067.js.gz` to run this test.
    fn fixture_player() -> Option<String> {
        use std::io::Read;
        let path = std::env::var_os("FOLIA_YTM_PLAYER_FIXTURE")?;
        let compressed = std::fs::read(path).ok()?;
        let mut source = String::new();
        flate2::read::GzDecoder::new(&compressed[..]).read_to_string(&mut source).ok()?;
        Some(source)
    }

    #[test]
    fn real_player_fixture_solves_known_sig_and_n_challenges_in_quickjs() {
        let Some(source) = fixture_player() else {
            eprintln!("skipping: FOLIA_YTM_PLAYER_FIXTURE is not set");
            return;
        };
        let prepared = prepare_player_js(&source).unwrap();
        let mut engine = Engine::new().unwrap();
        engine.evaluate(&prepared, INIT_TIMEOUT).unwrap();
        let exported = engine.context.with(|ctx| ctx.eval::<String, _>("typeof _yt_player.__foliaSolve")).unwrap();
        assert_eq!(exported, "function");
        let solution = engine.solve(&Some("abcdef".to_owned()), &Some("rYKKd90cGmViBQaX".to_owned())).unwrap();
        assert_eq!(solution.sig.as_deref(), Some("cedbf"));
        assert_eq!(solution.n.as_deref(), Some("YpzULeVdWNBp"));
    }

    #[test]
    fn unrelated_alr_uses_are_not_called_constructors() {
        let source = "d.get(\"alr\")||d.set(\"alr\",\"yes\");";
        assert!(solver_constructor(source).is_none());
    }
}
