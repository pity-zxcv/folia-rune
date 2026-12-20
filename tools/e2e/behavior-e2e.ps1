param(
    [string]$Exe = "",
    [string]$RepoRoot = ""
)
$ErrorActionPreference = "Stop"
if ([string]::IsNullOrWhiteSpace($RepoRoot)) {
    $RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
}
if ([string]::IsNullOrWhiteSpace($Exe)) {
    $Exe = Join-Path $env:LOCALAPPDATA "cargo-targets\folia-d3\release\folia-app-rune.exe"
}
$debugToken = [Guid]::NewGuid().ToString("N")
$stamp = [Guid]::NewGuid().ToString("N").Substring(0, 8)
$e2eHome = Join-Path $env:TEMP "folia-e2e-$stamp"
$music = Join-Path $e2eHome "SyntheticMusic"
$electronProfile = Join-Path $e2eHome "SyntheticElectronProfile"
New-Item -ItemType Directory -Force -Path $music, $electronProfile | Out-Null

function Get-FreePort {
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = ($listener.LocalEndpoint).Port
    $listener.Stop()
    return $port
}
$debugPort = Get-FreePort
$phonePort = Get-FreePort
$base = "http://127.0.0.1:$debugPort"

$ffmpeg = (Get-Command ffmpeg -ErrorAction SilentlyContinue).Source
if (-not $ffmpeg) { throw "ffmpeg is required to generate the synthetic sine-wave fixtures" }
$fixtures = @(
    @{ file = "01-alpha.flac"; freq = 440; title = "Alpha Tone"; artist = "E2E Artist"; album = "E2E Album"; args = @("-c:a", "flac") },
    @{ file = "02-beta.mp3"; freq = 550; title = "Beta Tone"; artist = "E2E Artist"; album = "E2E Album"; args = @("-c:a", "libmp3lame", "-b:a", "128k") },
    @{ file = "03-gamma.flac"; freq = 660; title = "Gamma Tone"; artist = "E2E Artist"; album = "E2E Album 2"; args = @("-c:a", "flac") }
)
foreach ($f in $fixtures) {
    $target = Join-Path $music $f.file
    $sine = "sine=frequency=$($f.freq):duration=30:sample_rate=44100"
    $ffArgs = @("-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", $sine, "-metadata", "title=$($f.title)", "-metadata", "artist=$($f.artist)", "-metadata", "album=$($f.album)", "-y") + $f.args + @($target)
    & $ffmpeg @ffArgs
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $target)) { throw "ffmpeg fixture generation failed for $($f.file)" }
}

# Synthetic Electron-style portable settings bundle: format `folia-settings` v1.
$bundle = @{
    format = "folia-settings"
    version = 1
    createdAt = "2026-12-20T00:00:00.000Z"
    app = @{ version = "0.8.4"; platform = "Win32" }
    settings = @{
        appearance = @{
            theme = "light"; follow_system_theme = $false; lyrics_font_scale = 1.2; visualizer = "still"
            visualizer_background_mode = "monet"
        }
        general = @{ auto_check_update = $false; home_tab = "local"; update_channel = "beta" }
        desktop = @{
            minimize_to_tray = $false; close_to_tray = $true; main_always_on_top = $true
            hide_fullscreen_button = $true; open_player_on_launch = $false
            hotkeys = @{ recognize = "shift+alt+KeyR" }
        }
        player = @{ always_show_back_button = $true; header_blur = $true; bottom_bar_offset = 64.0 }
        playback = @{ entry_view = "stay"; auto_skip_unplayable = $true; shuffle_round_no_repeat = $false }
        home = @{ library_suite = "grid"; remember_home_card_position = $false; local_library_auto_scan = $false }
        lyrics = @{ lyric_fallback_enabled = $false; auto_ai_segmentation = $true }
        interaction = @{ track_click_filtered_queue = $true }
        remote = @{ main_border = $false; phone_enabled = $false; phone_lan_enabled = $false; phone_port = $phonePort; listen_enabled = $false; jam_enabled = $false }
        stage = @{ obs_track_card = $false }
        ponder = @{ hint_visibility = "always" }
    }
}
$bundle | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath (Join-Path $electronProfile "folia-settings.json") -Encoding UTF8

$script:flows = New-Object System.Collections.Generic.List[object]
function Add-Flow([string]$Name, [bool]$Ok, [string]$Detail = "") {
    $script:flows.Add([pscustomobject]@{ Flow = $Name; Result = $(if ($Ok) { "PASS" } else { "FAIL" }); Detail = $Detail })
    $line = "[$(if ($Ok) { 'PASS' } else { 'FAIL' })] $Name$(if ($Detail) { ' — ' + $Detail })"
    Write-Host $line
}
function Invoke-Flow([string]$Name, [scriptblock]$Body) {
    try {
        $detail = & $Body
        Add-Flow $Name $true ([string]$detail)
    } catch {
        Add-Flow $Name $false $_.Exception.Message
    }
}

function Invoke-Json([string]$Method, [string]$Path, $Payload = $null) {
    $uri = "$base$Path"
    $headers = @{ "X-Folia-Debug-Token" = $debugToken }
    if ($Method -eq "GET") {
        $resp = Invoke-WebRequest -Uri $uri -Headers $headers -UseBasicParsing -TimeoutSec 5
        return ($resp.Content | ConvertFrom-Json)
    }
    $json = if ($Payload -is [string]) { $Payload } else { $Payload | ConvertTo-Json -Depth 30 -Compress }
    $resp = Invoke-WebRequest -Uri $uri -Method $Method -Headers $headers -Body $json -ContentType "application/json" -UseBasicParsing -TimeoutSec 8
    return ($resp.Content | ConvertFrom-Json)
}
function Send-Scene($Patch) {
    try { Invoke-Json "POST" "/api/debug/scene" $Patch | Out-Null } catch { }
}
function Get-State {
    Send-Scene @{ e2e_snapshot = $true }
    Start-Sleep -Milliseconds 35
    return Invoke-Json "GET" "/api/debug/ui-state"
}
function Wait-State([scriptblock]$Pred, [int]$TimeoutSec = 12) {
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    $last = $null
    while ((Get-Date) -lt $deadline) {
        try {
            $last = Get-State
            if (& $Pred $last) { return $last }
        } catch { }
        Start-Sleep -Milliseconds 150
    }
    $json = if ($last) { $last | ConvertTo-Json -Depth 8 -Compress } else { "<no state>" }
    throw "timed out waiting for state predicate: $($json.Substring(0, [Math]::Min(600, $json.Length)))"
}
function Send-Key([string]$Key, [bool]$Ctrl = $false, [bool]$Shift = $false, [bool]$Alt = $false) {
    $body = @{ type = "key"; key = $Key; ctrl = $Ctrl; shift = $Shift; alt = $Alt }
    return Invoke-Json "POST" "/api/debug/input" $body
}
function Send-Ime([string]$Text) {
    return Invoke-Json "POST" "/api/debug/input" @{ type = "ime"; text = $Text; action = "commit" }
}
function Get-SettingsJson($State) {
    return ($State.e2e.settings | ConvertTo-Json -Depth 20 -Compress)
}
function Run-Palette([string]$Id, [string]$InputText = "") {
    Send-Scene @{ palette_command = @{ id = $Id; input = $InputText } }
    $state = Wait-State { param($s) $s.e2e.last_action.kind -eq "palette" -and $s.e2e.last_action.id -eq $Id } 10
    if (-not $state.e2e.last_action.ok) { throw "palette command $Id returned ok=false" }
    return $state
}
function Connect-Tcp([int]$Port, [int]$TimeoutMs = 400) {
    $client = [System.Net.Sockets.TcpClient]::new()
    try {
        $task = $client.ConnectAsync("127.0.0.1", $Port)
        if (-not $task.Wait($TimeoutMs)) { return $false }
        return $client.Connected
    } catch { return $false } finally { try { $client.Close() } catch { } }
}

$proc = $null
$updaterProc = $null
$updaterScript = Join-Path $env:TEMP "folia-updater-$stamp.cjs"
$updaterLog = Join-Path $env:TEMP "folia-updater-$stamp.log"
$committedHead = (& git -C $RepoRoot rev-parse --short HEAD 2>$null)
try {
    Get-Process -Name "folia-app-rune" -ErrorAction SilentlyContinue | ForEach-Object {
        try { $_.Kill() } catch { }
    }
    Start-Sleep -Milliseconds 400
    # Offline GitHub Releases API mock for the updater check (only the
    # pity-zxcv/folia-rune releases endpoint is served).
    $updaterPort = Get-FreePort
    $updaterSource = @'
const http = require('http');
const fs = require('fs');
const port = Number(process.argv[2]);
const log = process.argv[3];
const release = JSON.stringify([{
  tag_name: 'v99.0.0', name: 'Folia v99.0.0', draft: false, prerelease: false,
  html_url: 'https://github.com/pity-zxcv/folia-rune/releases/tag/v99.0.0', assets: []
}]);
const server = http.createServer((req, res) => {
  fs.appendFileSync(log, `${req.method} ${req.url}\n`);
  if (req.url.startsWith('/repos/pity-zxcv/folia-rune/releases')) {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(release);
  } else {
    res.writeHead(404);
    res.end();
  }
});
server.listen(port, '127.0.0.1');
'@
    Set-Content -LiteralPath $updaterScript -Value $updaterSource -Encoding ASCII
    Remove-Item -LiteralPath $updaterLog -ErrorAction SilentlyContinue
    $updaterProc = Start-Process -FilePath "node" -ArgumentList @($updaterScript, "$updaterPort", $updaterLog) -PassThru -WindowStyle Hidden
    $updaterReady = $false
    for ($attempt = 0; $attempt -lt 40 -and -not $updaterReady; $attempt++) {
        if (Connect-Tcp $updaterPort 100) { $updaterReady = $true } else { Start-Sleep -Milliseconds 100 }
    }
    if (-not $updaterReady) { throw "offline updater API mock did not start on port $updaterPort" }
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $Exe
    $psi.WorkingDirectory = $RepoRoot
    $psi.UseShellExecute = $false
    $psi.WindowStyle = [System.Diagnostics.ProcessWindowStyle]::Minimized
    $psi.EnvironmentVariables["FOLIA_HOME"] = $e2eHome
    $psi.EnvironmentVariables["FOLIA_DEBUG_API"] = "1"
    $psi.EnvironmentVariables["FOLIA_DEBUG_PORT"] = "$debugPort"
    $psi.EnvironmentVariables["FOLIA_DEBUG_TOKEN"] = $debugToken
    $psi.EnvironmentVariables["FOLIA_DISCORD_CLIENT_ID"] = "123456789012345678"
    $psi.EnvironmentVariables["FOLIA_UPDATE_API_BASE"] = "http://127.0.0.1:$updaterPort"
    $psi.EnvironmentVariables["RUST_LOG"] = "warn"
    $proc = [System.Diagnostics.Process]::Start($psi)
    $deadline = (Get-Date).AddSeconds(25)
    $version = $null
    while ((Get-Date) -lt $deadline -and -not $version) {
        try { $version = Invoke-Json "GET" "/api/debug/version" } catch { Start-Sleep -Milliseconds 200 }
    }
    if (-not $version) { throw "debug API did not become ready at $base" }
    if ($proc.HasExited) { throw "app exited before E2E flows (code $($proc.ExitCode))" }
    Start-Sleep -Milliseconds 300
    Send-Scene @{ e2e_snapshot = $true }
    Start-Sleep -Milliseconds 200

    Invoke-Flow "debug_api_ready" {
        $clock = Invoke-Json "GET" "/api/debug/clock"
        if (-not ($clock.mono_ms -ge 0)) { throw "invalid clock payload" }
        return "app=$($version.app) framework=$($version.framework) build=$($version.build)"
    }

    Invoke-Flow "onboarding_prompt_hosts" {
        $s = Wait-State { param($x) $x.e2e.onboarding.prompt -eq "playback-entry-view" } 10
        $seenHosts = @("playback-entry-view")
        Send-Scene @{ onboarding_choice = "player" }
        $s = Wait-State { param($x) $x.e2e.settings.playback.entry_view -eq "player" -and ($x.e2e.onboarding.seen -contains "playback-entry-view") } 8
        if ($s.e2e.onboarding.prompt -ne "local-folder-access") { throw "next prompt expected local-folder-access, got $($s.e2e.onboarding.prompt)" }
        $seenHosts += $s.e2e.onboarding.prompt
        Send-Scene @{ onboarding_prompt = "close" }
        $s = Wait-State { param($x) $x.e2e.onboarding.prompt -eq "legacy-models" } 8
        $seenHosts += $s.e2e.onboarding.prompt
        Send-Scene @{ onboarding_prompt = "close" }
        $s = Wait-State { param($x) $x.e2e.onboarding.prompt -eq "qishui-retired" } 8
        $seenHosts += $s.e2e.onboarding.prompt
        Send-Scene @{ onboarding_prompt = "close" }
        $s = Wait-State { param($x) $null -eq $x.e2e.onboarding.prompt -and ($x.e2e.onboarding.seen.Count -ge 4) } 8
        # Explicitly exercise each host id again (then dismiss) to prove all four hosts render.
        foreach ($id in @("legacy-models", "local-folder-access", "qishui-retired", "playback-entry-view")) {
            Send-Scene @{ onboarding_prompt = $id }
            $s = Wait-State { param($x) $x.e2e.onboarding.prompt -eq $id } 6
            Send-Scene @{ onboarding_prompt = "close" }
        }
        return "hosts=$($seenHosts -join ',') seen=$($s.e2e.onboarding.seen.Count)"
    }

    Invoke-Flow "electron_profile_import" {
        Send-Scene @{ electron_import = $electronProfile }
        $s = Wait-State { param($x) $x.e2e.last_action.kind -eq "electron_import" } 10
        if (-not $s.e2e.last_action.ok) { throw "import failed: $($s.e2e.last_action.error)" }
        $g = $s.e2e.settings
        $checks = @(
            ($g.appearance.theme -eq "light"),
            ($g.appearance.visualizer -eq "still"),
            ($g.desktop.close_to_tray -eq $true),
            ($g.desktop.main_always_on_top -eq $true),
            ($g.player.header_blur -eq $true),
            ($g.playback.entry_view -eq "stay"),
            ($g.home.library_suite -eq "grid"),
            ($g.home.local_library_auto_scan -eq $false),
            ($g.lyrics.lyric_fallback_enabled -eq $false),
            ($g.interaction.track_click_filtered_queue -eq $true),
            ($g.remote.phone_enabled -eq $false),
            ($g.remote.phone_port -eq $phonePort),
            ($g.stage.obs_track_card -eq $false),
            ($g.ponder.hint_visibility -eq "always")
        )
        if ($checks -contains $false) { throw "settings bundle import did not apply all groups: $($g | ConvertTo-Json -Depth 4 -Compress)" }
        return "groups=$($s.e2e.last_action.groups) theme=light suite=grid entry=stay"
    }

    Invoke-Flow "global_recognize_hotkey" {
        $s = Wait-State {
            param($x)
            (@($x.e2e.global_shortcuts | Where-Object { $_.action -eq "recognize" -and $_.accelerator -eq "shift+alt+KeyR" -and $_.registered -eq $true })).Count -ge 1
        } 12
        Send-Scene @{ global_shortcut = "shift+alt+KeyR" }
        $s = Wait-State { param($x) $x.e2e.last_action.kind -eq "global_shortcut" -and $x.e2e.last_action.ok -eq $true -and $x.e2e.recognition.open -eq $true } 10
        if ($s.e2e.recognition.opened_by_hotkeys -lt 1) { throw "recognize hotkey did not reach the recognition sheet" }
        Send-Scene @{ recognition_action = "source-microphone" }
        $s = Wait-State { param($x) $x.e2e.recognition.source -eq "microphone" } 8
        Send-Key "Escape" | Out-Null
        $s = Wait-State { param($x) $x.e2e.recognition.open -eq $false } 8
        return "registered=shift+alt+KeyR action=recognize sheet_opened=$($s.e2e.recognition.opened_by_hotkeys) source_switch=true"
    }

    Invoke-Flow "system_proxy_session" {
        $s = Wait-State { param($x) $x.e2e.network_proxy.mode -eq "system" } 8
        if ($s.e2e.network_proxy.system.readable -ne $true) { throw "system proxy settings not readable" }
        if ($s.e2e.network_proxy.system.source -ne "windows-registry") { throw "expected Windows registry proxy source, got $($s.e2e.network_proxy.system.source)" }
        Send-Scene @{ proxy_action = @{ mode = "off" } }
        $s = Wait-State { param($x) $x.e2e.last_action.kind -eq "proxy" -and $x.e2e.network_proxy.mode -eq "off" -and $x.e2e.network_proxy.active.proxy_mode -eq "off" } 8
        Send-Scene @{ proxy_action = @{ mode = "custom"; url = "http://127.0.0.1:8888" } }
        $s = Wait-State { param($x) $x.e2e.network_proxy.mode -eq "custom" -and $x.e2e.network_proxy.active.proxy_mode -eq "custom" -and $x.e2e.network_proxy.custom_proxy_url -eq "http://127.0.0.1:8888" } 8
        Send-Scene @{ proxy_action = @{ mode = "system" } }
        $s = Wait-State { param($x) $x.e2e.network_proxy.mode -eq "system" -and $x.e2e.network_proxy.active.proxy_mode -eq "system" } 8
        return "source=windows-registry readable=true enabled=$($s.e2e.network_proxy.system.enabled) modes=system/off/custom applied=true"
    }

    Invoke-Flow "library_scan_synthetic_audio" {
        Send-Scene @{ import_folder = $music }
        $s = Wait-State { param($x) $x.e2e.library_rows -ge 3 } 20
        $s = Wait-State { param($x) $x.e2e.collection_rows -ge 1 } 10
        return "library_rows=$($s.e2e.library_rows) collection_rows=$($s.e2e.collection_rows)"
    }

    Invoke-Flow "playback_play_pause_seek_next" {
        Send-Scene @{ play_local = 0 }
        $s = Wait-State { param($x) $x.e2e.queue_len -ge 3 -and $x.playback.track_title -ne "" } 12
        $firstTitle = $s.playback.track_title
        $firstIndex = $s.e2e.queue_index
        if ($s.playback.state -ne "Playing") { $s = Wait-State { param($x) $x.playback.state -eq "Playing" } 8 }
        Send-Scene @{ play = $false }
        $s = Wait-State { param($x) $x.playback.state -eq "Paused" } 8
        Send-Scene @{ seek = 1.25 }
        $s = Wait-State { param($x) $x.playback.position -ge 1.0 } 8
        Send-Scene @{ play = $true }
        $s = Wait-State { param($x) $x.playback.state -eq "Playing" } 8
        Send-Scene @{ advance = $true }
        $s = Wait-State { param($x) $x.e2e.queue_index -ne $firstIndex -and $x.playback.track_title -ne $firstTitle } 8
        $nextTitle = $s.playback.track_title
        return "first=$firstTitle next=$nextTitle position=$([Math]::Round($s.playback.position,2))"
    }

    Invoke-Flow "discord_presence_opt_in" {
        $s = Get-State
        if ($s.e2e.settings.presence.discord_enabled -ne $false) { throw "Discord presence must be off by default" }
        Send-Scene @{ play_local = 0 }
        $s = Wait-State { param($x) $x.playback.state -eq "Playing" -and $x.playback.track_title -ne "" } 10
        Send-Scene @{ discord_presence = @{ enabled = $true; when_paused = $true; buttons = $false } }
        $s = Wait-State {
            param($x)
            $x.e2e.settings.presence.discord_enabled -eq $true -and $x.e2e.presence_host.running -eq $true -and $x.e2e.presence_host.client_id_configured -eq $true -and $x.e2e.presence_host.updates_sent -ge 1 -and $x.e2e.presence_host.last_identity -ne $null
        } 12
        if ($s.e2e.settings.presence.discord_when_paused -ne $true -or $s.e2e.settings.presence.discord_buttons -ne $false) { throw "Discord options not saved" }
        $updates = $s.e2e.presence_host.updates_sent
        Send-Scene @{ discord_presence = @{ enabled = $false } }
        $s = Wait-State { param($x) $x.e2e.settings.presence.discord_enabled -eq $false -and $x.e2e.presence_host.running -eq $false -and $x.e2e.presence_host.clears_sent -ge 1 } 10
        return "default_off=true enabled_worker=true updates_sent=$updates disabled_cleared=true"
    }

    Invoke-Flow "queue_add_remove_reorder" {
        $s = Get-State
        $before = @($s.e2e.queue)
        $activeIndex = [int]$s.e2e.queue_index
        $removeIndex = if ($activeIndex -eq 0) { 1 } else { 0 }
        $removedId = [int]$before[$removeIndex]
        Send-Scene @{ queue_remove = $removeIndex }
        $s = Wait-State { param($x) (@($x.e2e.queue).Count -eq ($before.Count - 1)) } 8
        $afterRemove = @($s.e2e.queue)
        Send-Scene @{ enqueue = $removeIndex }
        $s = Wait-State { param($x) (@($x.e2e.queue).Count -eq $before.Count) } 8
        $afterAdd = @($s.e2e.queue)
        Send-Scene @{ queue_move = @(0, 1) }
        $s = Wait-State { param($x) (@($x.e2e.queue)[0] -eq $afterAdd[1]) } 8
        return "before=$($before.Count) removed=$($afterRemove.Count) re-added=$($afterAdd.Count) reordered=true removed_id=$removedId"
    }

    Invoke-Flow "shuffle_round_no_repeat" {
        $s = Run-Palette "settings-toggle-shuffle-round-no-repeat"
        if (-not $s.e2e.settings.playback.shuffle_round_no_repeat) { throw "shuffle_round_no_repeat not enabled" }
        $s = Run-Palette "playback-shuffle"
        $s = Wait-State { param($x) $null -ne $x.e2e.shuffle_round } 8
        $played = @($s.e2e.shuffle_round.played).Count
        return "shuffle_round_order_hash=$($s.e2e.shuffle_round.order_hash) played=$played"
    }

    Invoke-Flow "playlist_create_add_remove_reorder_play" {
        $s = Get-State
        $ids = @($s.e2e.queue | Select-Object -Unique)
        if ($ids.Count -lt 2) { throw "need two library track ids for playlist flow" }
        Send-Scene @{ playlist_action = @{ action = "open" } }
        Send-Scene @{ playlist_action = @{ action = "create"; name = "E2E Mix" } }
        $s = Wait-State { param($x) (@($x.e2e.playlists | Where-Object { $_.name -eq "E2E Mix" }).Count -ge 1) } 10
        $playlist = @($s.e2e.playlists | Where-Object { $_.name -eq "E2E Mix" })[0]
        $pidValue = [int]$playlist.id
        Send-Scene @{ playlist_action = @{ action = "add"; id = $pidValue; track_id = [int]$ids[0] } }
        Send-Scene @{ playlist_action = @{ action = "add"; id = $pidValue; track_id = [int]$ids[1] } }
        $s = Wait-State { param($x) (@($x.e2e.playlists | Where-Object { $_.id -eq $pidValue })[0].entries).Count -eq 2 } 10
        Send-Scene @{ playlist_action = @{ action = "select"; id = $pidValue } }
        Send-Scene @{ playlist_action = @{ action = "reorder"; id = $pidValue; index = 1; up = $true } }
        $s = Wait-State { param($x) (@($x.e2e.playlists | Where-Object { $_.id -eq $pidValue })[0].entries)[0] -eq $ids[1] } 10
        Send-Scene @{ playlist_action = @{ action = "remove"; id = $pidValue; index = 0 } }
        $s = Wait-State { param($x) (@($x.e2e.playlists | Where-Object { $_.id -eq $pidValue })[0].entries).Count -eq 1 } 10
        Send-Scene @{ playlist_action = @{ action = "play"; id = $pidValue; index = 0 } }
        $s = Wait-State { param($x) $x.e2e.queue_len -eq 1 } 10
        return "playlist_id=$pidValue entries_after_remove=1 queue_len=1"
    }

    Invoke-Flow "search_local_workspace" {
        Send-Scene @{ search_open = $true; search_source = "local" }
        $s = Wait-State { param($x) $x.e2e.search.open -eq $true -and $x.e2e.search.provider -eq "local" } 8
        Send-Ime "Alpha"
        Start-Sleep -Milliseconds 150
        Send-Scene @{ search_submit = $true }
        $s = Wait-State { param($x) $x.e2e.search.submitted -eq "Alpha" -and $x.e2e.search.results -ge 1 } 10
        Send-Scene @{ search_close = $true }
        return "provider=local submitted=Alpha results=$($s.e2e.search.results)"
    }

    Invoke-Flow "main_shortcuts" {
        $s = Get-State
        Start-Sleep -Milliseconds 200
        Send-Key "k" $true | Out-Null
        $s = Wait-State { param($x) $x.e2e.palette_open -eq $true } 8
        Send-Key "Escape" | Out-Null
        $s = Wait-State { param($x) $x.e2e.palette_open -eq $false } 8
        Send-Key "g" $true | Out-Null
        $s = Wait-State { param($x) $x.e2e.ponder_hint_open -eq $true } 8
        Send-Key "Escape" | Out-Null
        $s = Wait-State { param($x) $x.e2e.ponder_hint_open -eq $false } 8
        $before = (Get-State).playback.state
        Send-Key " " | Out-Null
        $s = Wait-State { param($x) $x.playback.state -ne $before } 8
        return "Ctrl+K palette, Escape close, Ctrl+G Ponder, Escape close, Space transport ($before -> $($s.playback.state))"
    }

    Invoke-Flow "settings_toggles_palette_50_plus" {
        $commands = @(
            "settings-toggle-auto-play-on-launch", "settings-toggle-auto-skip-unplayable",
            "settings-toggle-bottom-subtitle-overlay", "settings-toggle-cursor-auto-hide",
            "settings-toggle-cursor-idle-hide", "settings-toggle-daylight",
            "settings-toggle-follow-system-reduced-motion", "settings-toggle-fullscreen-titlebar-button",
            "settings-toggle-gridview-full-bleed-cover", "settings-toggle-gridview-square-cards",
            "settings-toggle-lattice-auto-focus", "settings-toggle-lattice-badge-current-only",
            "settings-toggle-lattice-radio-hide-upcoming", "settings-toggle-lattice-vignette",
            "settings-toggle-lattice-wall-form", "settings-toggle-main-window-titlebar",
            "settings-toggle-playback-fade", "settings-toggle-player-back-button",
            "settings-toggle-player-header-blur", "settings-toggle-progress-chorus-marker",
            "settings-toggle-reduce-lattice-motion", "settings-toggle-subtitle-background",
            "settings-toggle-titlebar-side", "settings-toggle-track-click-filtered-queue",
            "settings-toggle-track-switch-buttons", "settings-toggle-transcode-fallback",
            "settings-toggle-transparent", "desktop-toggle-background-throttling",
            "desktop-toggle-close-to-tray", "desktop-toggle-community-mods",
            "desktop-toggle-main-window-always-on-top", "desktop-toggle-native-smtc",
            "desktop-toggle-prevent-display-sleep", "desktop-toggle-remote-control-expand-cover",
            "desktop-toggle-remote-control-hide-titlebar", "desktop-toggle-remote-control-lyric-pairs",
            "desktop-toggle-remote-control-text-shade", "library-wall-backdrop-blur-toggle",
            "library-wall-backdrop-lyrics-toggle", "library-wall-collection-tilt-toggle",
            "library-wall-home-finite-toggle", "library-wall-seam-clear-toggle",
            "library-wall-stack-edges-toggle", "auto-ai-lyric-segmentation-toggle",
            "automix-toggle", "hifi-exclusive-toggle", "hifi-navidrome-toggle",
            "playback-entry-view-player", "playback-entry-view-lattice", "playback-entry-view-stay",
            "background-common", "background-latent", "background-nomand", "background-sora", "background-url",
            "visualizer-cadenza", "visualizer-cappella", "visualizer-claddagh", "visualizer-classic",
            "visualizer-diorama", "visualizer-fume", "visualizer-hanabi", "visualizer-lumiere",
            "visualizer-machi", "visualizer-monet", "visualizer-nebbia", "visualizer-partita",
            "visualizer-pendolo", "visualizer-sonnet", "visualizer-still", "visualizer-tempera",
            "visualizer-tilt", "visualizer-metaphor", "visualizer-tune"
        )
        $changed = 0
        foreach ($command in $commands) {
            $before = Get-SettingsJson (Get-State)
            Send-Scene @{ palette_command = @{ id = $command; input = "" } }
            $s = Wait-State { param($x) $x.e2e.last_action.kind -eq "palette" -and $x.e2e.last_action.id -eq $command } 10
            if (-not $s.e2e.last_action.ok) { throw "palette command $command ok=false" }
            $after = Get-SettingsJson $s
            if ($before -ne $after) { $changed += 1 } else { throw "palette command $command did not change app state" }
        }
        if ($commands.Count -lt 50) { throw "representative sample only $($commands.Count)" }
        return "commands=$($commands.Count) changed=$changed"
    }

    Invoke-Flow "phone_remote_enable_disable_port_closed" {
        if (Connect-Tcp $phonePort) { throw "phone remote port $phonePort already open while disabled" }
        Send-Scene @{ phone_remote = $true }
        $s = Wait-State { param($x) $x.e2e.phone.running -eq $true -and $x.e2e.phone.port -ne $null } 12
        $port = [int]$s.e2e.phone.port
        if (-not (Connect-Tcp $port)) { throw "phone remote did not listen on port $port after enable" }
        $s = Get-State
        $token = $s.e2e.phone.token
        if (-not $token) { throw "phone remote has no pairing token" }
        $phoneResp = Invoke-WebRequest -Uri "http://127.0.0.1:$port/api/state?token=$token" -UseBasicParsing -TimeoutSec 5
        if ($phoneResp.StatusCode -ne 200) { throw "phone state route failed" }
        Send-Scene @{ phone_remote = $false }
        $s = Wait-State { param($x) $x.e2e.phone.running -eq $false } 12
        Start-Sleep -Milliseconds 300
        if (Connect-Tcp $port) { throw "phone remote port $port still open after disable" }
        if (Connect-Tcp $phonePort) { throw "phone remote disabled port $phonePort unexpectedly open" }
        return "enabled_port=$port token_len=$($token.Length) disabled_port_closed=true"
    }

    Invoke-Flow "updater_github_check_offline" {
        $s = Get-State
        Send-Scene @{ update_check = $true }
        $s = Wait-State { param($x) $x.e2e.update.status -eq "available" } 15
        $availableVersion = $s.e2e.update.version
        if ($s.e2e.update.repository -ne "pity-zxcv/folia-rune") { throw "unexpected update repository $($s.e2e.update.repository)" }
        if ($s.e2e.update.page_url -ne "https://github.com/pity-zxcv/folia-rune/releases/tag/v99.0.0") { throw "unexpected page url $($s.e2e.update.page_url)" }
        if ($s.e2e.update.notice_visible -ne $true -or $s.e2e.update.link_allowed -ne $true) { throw "update-available notice/link not shown" }
        $requestLog = Get-Content -LiteralPath $updaterLog -Raw
        if ($requestLog -notmatch '/repos/pity-zxcv/folia-rune/releases') { throw "GitHub Releases API path not requested: $requestLog" }
        if ($updaterProc -and -not $updaterProc.HasExited) { $updaterProc.Kill(); $updaterProc.WaitForExit(3000) | Out-Null }
        Start-Sleep -Milliseconds 300
        Send-Scene @{ update_check = $true }
        $s = Wait-State { param($x) $x.e2e.update.status -eq "failed" } 15
        if ([string]::IsNullOrWhiteSpace([string]$s.e2e.update.error)) { throw "offline update failure had no error text" }
        if ($s.e2e.update.notice_visible -ne $false -or $s.e2e.update.link_allowed -ne $false) { throw "notice should clear after failed check" }
        return "api_path=/repos/pity-zxcv/folia-rune/releases available_version=$availableVersion notice_link=true offline_status=failed"
    }
}
finally {
    if ($proc) {
        try {
            if (-not $proc.HasExited) { $proc.Kill() }
            $proc.WaitForExit(5000) | Out-Null
        } catch { }
    }
    if ($updaterProc) {
        try { if (-not $updaterProc.HasExited) { $updaterProc.Kill(); $updaterProc.WaitForExit(3000) | Out-Null } } catch { }
    }
    Remove-Item -LiteralPath $updaterScript, $updaterLog -ErrorAction SilentlyContinue
    # Kill any lingering app process launched from this exact build path.
    Get-Process -Name "folia-app-rune", "folia-rune-w3" -ErrorAction SilentlyContinue | ForEach-Object {
        try { $_.Kill() } catch { }
    }
    Start-Sleep -Milliseconds 300
    if (Test-Path -LiteralPath $e2eHome) { Remove-Item -LiteralPath $e2eHome -Recurse -Force -ErrorAction SilentlyContinue }
}

$passed = @($script:flows | Where-Object { $_.Result -eq "PASS" }).Count
$failed = @($script:flows | Where-Object { $_.Result -eq "FAIL" }).Count
$lines = @(
    "# D3-5 behavior E2E results",
    "",
    "Generated: $([DateTime]::UtcNow.ToString('yyyy-MM-dd HH:mm:ss')) UTC",
    "Build: parity profile release (`CARGO_PROFILE_RELEASE_LTO=false`, `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`, `CARGO_INCREMENTAL=0`)",
    "Commit under test: ``$committedHead``",
    "Isolation: isolated temporary ``FOLIA_HOME`` (removed after run), synthetic sine-wave FLAC/MP3 fixtures via ffmpeg, authenticated debug API on loopback.",
    "",
    "| Flow | Result | Detail |",
    "|---|---|---|"
)
foreach ($flow in $script:flows) {
    $detail = ($flow.Detail -replace "`r", " " -replace "`n", " " -replace "\|", "\\|")
    $lines += "| $($flow.Flow) | $($flow.Result) | $detail |"
}
$lines += ""
$lines += "**Totals:** $passed passed, $failed failed, $($script:flows.Count) flows."
$resultsPath = Join-Path $RepoRoot "docs\parity\E2E-RESULTS.md"
$lines | Set-Content -LiteralPath $resultsPath -Encoding UTF8
Write-Host "E2E total: $passed passed, $failed failed"
if ($failed -gt 0) { exit 1 }
exit 0
