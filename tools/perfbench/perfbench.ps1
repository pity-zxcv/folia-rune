#requires -Version 5.1
<#
Folia performance budget bench (Phase 5, task D2).

Launches the release Rune app (folia-app-rune.exe) once per run with:
  * an isolated profile root through FOLIA_HOME (config/data/cache under it)
  * locale en seeded in general.toml (and the startup update check off)
  * FOLIA_DEBUG_API=1 on a loopback port picked for this invocation
    with a per-run FOLIA_DEBUG_TOKEN (at least 16 chars; random when unset)
  * RUNE_FRAME_LOG=<file> (the workspace enables rune's frame-profile feature)

Scenarios per run:
  cold_start          launch -> first drawn frame (frame log entry + present)
  idle_home           60s idle on the Collection (library/home) surface
  playing_home        60s playing the synthetic fixture, home surface visible
  player_visualizer   60s playing the fixture on Player (lyrics + visualizer)
  navigation_loop     20 rounds Collection -> Lattice -> Player, memory growth

Samples (external, summed over the app process tree):
  private bytes (commit, PagefileUsage), private working set, working set,
  CPU time (kernel+user) and GPU Process Memory counters if available.
  Frame timing comes from the rune frame log.

The tool writes <OutDir>/perf-<timestamp>.json and .md (plus latest copies),
prints a summary, and exits non-zero when a budget in perf-budgets.toml is
exceeded (unless -SkipGate is passed). It always terminates every app process
tree it started.
#>

[CmdletBinding()]
param(
    [string]$Exe = '',
    [string]$BudgetsPath = '',
    [string]$OutDir = '',
    [int]$Runs = 3,
    [int]$DurationSeconds = 60,
    [int]$NavRounds = 20,
    [int]$NavDwellMs = 450,
    [int]$WarmupSeconds = 3,
    [int]$FixtureSeconds = 180,
    [double]$BaselineSeconds = 3,
    [int]$Port = 0,
    [string]$AppLogLevel = 'error',
    [string]$AudioDevice = '',
    [switch]$StartupTrace,
    [switch]$SkipPreflight,
    [switch]$GpuOptional,
    [switch]$NavKeepPlaying,
    [switch]$SkipGate,
    [switch]$KeepWork,
    [string]$WorkRoot = ''
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$script:RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$script:Proc = $null
$script:AppPid = 0
$script:DebugBase = ''
$script:AppVersion = $null
$script:EngineAvailable = $null
$script:ExePath = $Exe
$script:BudgetsFile = $BudgetsPath
$script:OutDirectory = $OutDir
$script:WorkDirectory = $WorkRoot
$script:DurationSeconds = $DurationSeconds
$script:NavRounds = $NavRounds
$script:NavDwellMs = $NavDwellMs
$script:WarmupSeconds = $WarmupSeconds
$script:FixtureSeconds = $FixtureSeconds
$script:BaselineSeconds = $BaselineSeconds
$script:FixedPort = $Port
$script:AppLogLevel = $AppLogLevel
$script:AudioDevice = $AudioDevice
$script:StartupTrace = [bool]$StartupTrace
$script:SkipPreflight = [bool]$SkipPreflight
$script:GpuOptional = [bool]$GpuOptional
$script:NavKeepPlaying = [bool]$NavKeepPlaying
$script:SkipGate = [bool]$SkipGate
$script:DebugToken = if ($env:FOLIA_DEBUG_TOKEN -and $env:FOLIA_DEBUG_TOKEN.Trim().Length -ge 16) {
    $env:FOLIA_DEBUG_TOKEN.Trim()
} else {
    [guid]::NewGuid().ToString('N')
}

$nativeSource = @'
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class FoliaPerfNative
{
    [StructLayout(LayoutKind.Sequential)]
    private struct PROCESS_MEMORY_COUNTERS
    {
        public uint cb;
        public uint PageFaultCount;
        public UIntPtr PeakWorkingSetSize;
        public UIntPtr WorkingSetSize;
        public UIntPtr QuotaPeakPagedPoolUsage;
        public UIntPtr QuotaPagedPoolUsage;
        public UIntPtr QuotaPeakNonPagedPoolUsage;
        public UIntPtr QuotaNonPagedPoolUsage;
        public UIntPtr PagefileUsage;
        public UIntPtr PeakPagefileUsage;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Ansi)]
    private struct PROCESSENTRY32
    {
        public uint dwSize;
        public uint cntUsage;
        public uint th32ProcessID;
        public IntPtr th32DefaultHeapID;
        public uint th32ModuleID;
        public uint cntThreads;
        public uint th32ParentProcessID;
        public int pcPriClassBase;
        public uint dwFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string szExeFile;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct RECT
    {
        public int left;
        public int top;
        public int right;
        public int bottom;
    }

    private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    private sealed class WindowSearch
    {
        public uint Target;
        public IntPtr Best = IntPtr.Zero;
        public long BestArea = 0;
        public int BestWidth = 0;
        public int BestHeight = 0;
        public bool Callback(IntPtr hWnd, IntPtr lParam)
        {
            uint pid;
            GetWindowThreadProcessId(hWnd, out pid);
            if (pid != Target) return true;
            if (!IsWindowVisible(hWnd)) return true;
            RECT r;
            if (!GetWindowRect(hWnd, out r)) return true;
            int w = r.right - r.left;
            int h = r.bottom - r.top;
            if (w <= 0 || h <= 0) return true;
            long area = (long)w * (long)h;
            if (area > BestArea)
            {
                BestArea = area;
                Best = hWnd;
                BestWidth = w;
                BestHeight = h;
            }
            return true;
        }
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr CreateToolhelp32Snapshot(uint flags, uint pid);

    [DllImport("kernel32.dll", CharSet = CharSet.Ansi, SetLastError = true)]
    private static extern bool Process32First(IntPtr snapshot, ref PROCESSENTRY32 entry);

    [DllImport("kernel32.dll", CharSet = CharSet.Ansi, SetLastError = true)]
    private static extern bool Process32Next(IntPtr snapshot, ref PROCESSENTRY32 entry);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool CloseHandle(IntPtr handle);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetProcessTimes(IntPtr handle, out long creation, out long exit, out long kernel, out long user);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool TerminateProcess(IntPtr handle, uint code);

    [DllImport("psapi.dll", SetLastError = true)]
    private static extern bool GetProcessMemoryInfo(IntPtr handle, out PROCESS_MEMORY_COUNTERS counters, uint size);

    [DllImport("ntdll.dll")]
    private static extern int NtQueryInformationProcess(IntPtr handle, int infoClass, IntPtr buffer, int length, out int returnLength);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);

    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll")]
    private static extern bool IsIconic(IntPtr hWnd);

    [DllImport("user32.dll")]
    private static extern bool ShowWindow(IntPtr hWnd, int command);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int cx, int cy, uint flags);

    [DllImport("user32.dll")]
    private static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr SendMessageTimeoutW(IntPtr hWnd, uint msg, UIntPtr wParam, IntPtr lParam, uint flags, uint timeout, out UIntPtr result);

    [DllImport("kernel32.dll")]
    private static extern bool QueryPerformanceCounter(out long counter);

    [DllImport("kernel32.dll")]
    private static extern bool QueryPerformanceFrequency(out long frequency);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint SetThreadExecutionState(uint flags);

    private static Thread keepAwakeThread = null;
    private static volatile bool keepAwakeRunning = false;
    private static AutoResetEvent keepAwakeGate = new AutoResetEvent(false);
    private static uint keepAwakeResult = 0;

    public static void StartKeepAwake()
    {
        // A benchmark must not be measured with the monitor powered off:
        // DXGI present then stalls for seconds waiting for a vblank. Hold a
        // per-thread power request from a dedicated persistent thread for
        // the lifetime of the harness; it does not change any system power
        // setting. The thread re-asserts the request every 15s in case the
        // shell clears continuous state.
        lock (typeof(FoliaPerfNative))
        {
            if (keepAwakeThread != null) return;
            keepAwakeRunning = true;
            keepAwakeThread = new Thread(delegate()
            {
                const uint ES_CONTINUOUS = 0x80000000;
                const uint ES_DISPLAY_REQUIRED = 0x00000002;
                const uint ES_SYSTEM_REQUIRED = 0x00000001;
                uint flags = ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED;
                keepAwakeResult = SetThreadExecutionState(flags);
                while (keepAwakeRunning)
                {
                    if (keepAwakeGate.WaitOne(15000)) break;
                    if (!keepAwakeRunning) break;
                    keepAwakeResult = SetThreadExecutionState(flags);
                }
                SetThreadExecutionState(ES_CONTINUOUS);
            });
            keepAwakeThread.IsBackground = true;
            keepAwakeThread.Start();
        }
    }

    public static void StopKeepAwake()
    {
        lock (typeof(FoliaPerfNative))
        {
            keepAwakeRunning = false;
            if (keepAwakeThread != null) keepAwakeGate.Set();
        }
    }

    public static void ForceMonitorOn()
    {
        try
        {
            UIntPtr result;
            SendMessageTimeoutW(new IntPtr(0xffff), 0x0112, new UIntPtr(0xF170), new IntPtr(-1), 0x0002, 1000, out result);
        }
        catch
        {
        }
    }

    public static uint TickKeepAwake()
    {
        // Re-assert the display/system-awake request from whichever PowerShell
        // thread is currently running the harness; called repeatedly by the
        // sampling and wait loops so a per-thread state cannot lapse.
        return SetThreadExecutionState(0x80000000 | 0x00000002 | 0x00000001);
    }

    private static long qpcFrequency = 0;

    public static long NowNs()
    {
        if (qpcFrequency == 0)
        {
            long f;
            QueryPerformanceFrequency(out f);
            qpcFrequency = f > 0 ? f : 1;
        }
        long c;
        QueryPerformanceCounter(out c);
        long seconds = c / qpcFrequency;
        long remainder = c % qpcFrequency;
        return seconds * 1000000000L + (remainder * 1000000000L) / qpcFrequency;
    }

    private static string Escape(string text)
    {
        if (text == null) return "";
        StringBuilder sb = new StringBuilder(text.Length + 8);
        for (int i = 0; i < text.Length; i++)
        {
            char ch = text[i];
            if (ch == '\\' || ch == '"') { sb.Append('\\'); sb.Append(ch); }
            else if (ch < ' ') { sb.Append('?'); }
            else { sb.Append(ch); }
        }
        return sb.ToString();
    }

    private static Dictionary<uint, uint> SnapshotParents(out Dictionary<uint, string> names)
    {
        Dictionary<uint, uint> parents = new Dictionary<uint, uint>();
        names = new Dictionary<uint, string>();
        IntPtr snapshot = CreateToolhelp32Snapshot(0x00000002, 0);
        if (snapshot == IntPtr.Zero || snapshot == new IntPtr(-1)) return parents;
        try
        {
            PROCESSENTRY32 entry = new PROCESSENTRY32();
            entry.dwSize = (uint)Marshal.SizeOf(typeof(PROCESSENTRY32));
            if (Process32First(snapshot, ref entry))
            {
                do
                {
                    parents[entry.th32ProcessID] = entry.th32ParentProcessID;
                    names[entry.th32ProcessID] = entry.szExeFile;
                    entry.dwSize = (uint)Marshal.SizeOf(typeof(PROCESSENTRY32));
                }
                while (Process32Next(snapshot, ref entry));
            }
        }
        finally
        {
            CloseHandle(snapshot);
        }
        return parents;
    }

    private static bool IsDescendant(uint pid, uint root, Dictionary<uint, uint> parents)
    {
        uint current = pid;
        for (int i = 0; i < 64; i++)
        {
            if (current == root) return true;
            uint parent;
            if (!parents.TryGetValue(current, out parent)) return false;
            if (parent == 0 || parent == current) return false;
            current = parent;
        }
        return false;
    }

    private static bool QueryVm(IntPtr handle, ref long privateBytes, ref long workingSet, ref long privateWorkingSet)
    {
        IntPtr buffer = Marshal.AllocHGlobal(112);
        try
        {
            int returnLength;
            int status = NtQueryInformationProcess(handle, 3, buffer, 112, out returnLength);
            if (status != 0) return false;
            workingSet = Marshal.ReadInt64(buffer, 32);
            privateBytes = Marshal.ReadInt64(buffer, 72);
            privateWorkingSet = Marshal.ReadInt64(buffer, 96);
            return true;
        }
        catch
        {
            return false;
        }
        finally
        {
            Marshal.FreeHGlobal(buffer);
        }
    }

    public static string SampleTree(uint rootPid)
    {
        try
        {
            Dictionary<uint, string> names;
            Dictionary<uint, uint> parents = SnapshotParents(out names);
            List<string> processes = new List<string>();
            long sumPrivate = 0, sumWorkingSet = 0, sumPws = 0, sumCpu = 0;
            int count = 0, skipped = 0, pwsMissing = 0;
            foreach (KeyValuePair<uint, uint> pair in parents)
            {
                uint pid = pair.Key;
                if (!IsDescendant(pid, rootPid, parents)) continue;
                IntPtr handle = OpenProcess(0x1410, false, pid);
                if (handle == IntPtr.Zero) handle = OpenProcess(0x1000, false, pid);
                if (handle == IntPtr.Zero) { skipped++; continue; }
                long privateBytes = 0, workingSet = 0, pws = 0, cpu = 0;
                bool pwsOk = false;
                bool memoryOk = false;
                try
                {
                    if (QueryVm(handle, ref privateBytes, ref workingSet, ref pws))
                    {
                        memoryOk = true;
                        pwsOk = true;
                    }
                    else
                    {
                        PROCESS_MEMORY_COUNTERS counters = new PROCESS_MEMORY_COUNTERS();
                        counters.cb = (uint)Marshal.SizeOf(typeof(PROCESS_MEMORY_COUNTERS));
                        if (GetProcessMemoryInfo(handle, out counters, counters.cb))
                        {
                            privateBytes = (long)counters.PagefileUsage.ToUInt64();
                            workingSet = (long)counters.WorkingSetSize.ToUInt64();
                            pws = 0;
                            memoryOk = true;
                        }
                    }
                    long creation, exit, kernel, user;
                    if (GetProcessTimes(handle, out creation, out exit, out kernel, out user))
                    {
                        cpu = kernel + user;
                    }
                }
                finally
                {
                    CloseHandle(handle);
                }
                if (!memoryOk) { skipped++; continue; }
                if (!pwsOk) pwsMissing++;
                sumPrivate += privateBytes;
                sumWorkingSet += workingSet;
                sumPws += pws;
                sumCpu += cpu;
                count++;
                string name = "";
                if (names.ContainsKey(pid)) name = names[pid];
                processes.Add(String.Format(
                    "{{\"pid\":{0},\"ppid\":{1},\"name\":\"{2}\",\"private_bytes\":{3},\"working_set_bytes\":{4},\"private_working_set_bytes\":{5},\"cpu_100ns\":{6}}}",
                    pid, parents[pid], Escape(name), privateBytes, workingSet, pws, cpu));
            }
            string body = String.Join(",", processes.ToArray());
            return String.Format(
                "{{\"ok\":true,\"root\":{0},\"count\":{1},\"skipped\":{2},\"pws_missing\":{3},\"sum\":{{\"private_bytes\":{4},\"working_set_bytes\":{5},\"private_working_set_bytes\":{6},\"cpu_100ns\":{7}}},\"processes\":[{8}]}}",
                rootPid, count, skipped, pwsMissing, sumPrivate, sumWorkingSet, sumPws, sumCpu, body);
        }
        catch (Exception error)
        {
            return "{\"ok\":false,\"error\":\"" + Escape(error.Message) + "\"}";
        }
    }

    public static int KillTree(uint rootPid)
    {
        try
        {
            Dictionary<uint, string> names;
            Dictionary<uint, uint> parents = SnapshotParents(out names);
            List<uint> targets = new List<uint>();
            foreach (KeyValuePair<uint, uint> pair in parents)
            {
                if (IsDescendant(pair.Key, rootPid, parents)) targets.Add(pair.Key);
            }
            if (!targets.Contains(rootPid)) targets.Add(rootPid);
            int killed = 0;
            foreach (uint pid in targets)
            {
                IntPtr handle = OpenProcess(0x0001, false, pid);
                if (handle == IntPtr.Zero) continue;
                if (TerminateProcess(handle, 1)) killed++;
                CloseHandle(handle);
            }
            return killed;
        }
        catch
        {
            return 0;
        }
    }

    public static string BringToFront(uint targetPid)
    {
        try
        {
            WindowSearch search = new WindowSearch();
            search.Target = targetPid;
            EnumWindows(new EnumWindowsProc(search.Callback), IntPtr.Zero);
            if (search.Best == IntPtr.Zero) return "{\"found\":false}";
            if (IsIconic(search.Best)) ShowWindow(search.Best, 9);
            else ShowWindow(search.Best, 5);
            const uint swp = 0x0002 | 0x0001 | 0x0040 | 0x0010; // NOMOVE | NOSIZE | SHOWWINDOW | NOACTIVATE
            SetWindowPos(search.Best, new IntPtr(-1), 0, 0, 0, 0, swp);
            SetForegroundWindow(search.Best);
            return String.Format(
                "{{\"found\":true,\"hwnd\":{0},\"width\":{1},\"height\":{2}}}",
                search.Best.ToInt64(), search.BestWidth, search.BestHeight);
        }
        catch (Exception error)
        {
            return "{\"found\":false,\"error\":\"" + Escape(error.Message) + "\"}";
        }
    }

    public static string ReadShared(string path)
    {
        try
        {
            if (!File.Exists(path)) return "";
            using (FileStream stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            using (StreamReader reader = new StreamReader(stream, Encoding.UTF8))
            {
                return reader.ReadToEnd();
            }
        }
        catch
        {
            return "";
        }
    }

    public static long WriteSineWav(string path, int seconds, int rate, double hz, double amplitude)
    {
        int samples = seconds * rate;
        int dataBytes = samples * 2;
        using (FileStream stream = new FileStream(path, FileMode.Create, FileAccess.Write))
        using (BinaryWriter writer = new BinaryWriter(stream))
        {
            writer.Write(Encoding.ASCII.GetBytes("RIFF"));
            writer.Write(36 + dataBytes);
            writer.Write(Encoding.ASCII.GetBytes("WAVE"));
            writer.Write(Encoding.ASCII.GetBytes("fmt "));
            writer.Write(16);
            writer.Write((short)1);
            writer.Write((short)1);
            writer.Write(rate);
            writer.Write(rate * 2);
            writer.Write((short)2);
            writer.Write((short)16);
            writer.Write(Encoding.ASCII.GetBytes("data"));
            writer.Write(dataBytes);
            int block = rate;
            byte[] buffer = new byte[block * 2];
            int total = 0;
            while (total < samples)
            {
                int n = Math.Min(block, samples - total);
                for (int i = 0; i < n; i++)
                {
                    double t = (double)(total + i) / (double)rate;
                    short value = (short)Math.Round(Math.Sin(2.0 * Math.PI * hz * t) * amplitude * 32767.0);
                    buffer[2 * i] = (byte)(value & 0xFF);
                    buffer[2 * i + 1] = (byte)((value >> 8) & 0xFF);
                }
                writer.Write(buffer, 0, n * 2);
                total += n;
            }
        }
        return (long)dataBytes + 44;
    }

    public static double Percentile(double[] values, double p)
    {
        if (values == null || values.Length == 0) return double.NaN;
        double[] copy = (double[])values.Clone();
        Array.Sort(copy);
        int rank = (int)Math.Ceiling(p * copy.Length) - 1;
        if (rank < 0) rank = 0;
        if (rank >= copy.Length) rank = copy.Length - 1;
        return copy[rank];
    }
}
'@

Add-Type -TypeDefinition $nativeSource -Language CSharp

# ---------------------------------------------------------------------------
# Small helpers
# ---------------------------------------------------------------------------

function Round-OrNull {
    param($Value, [int]$Digits = 2)
    if ($null -eq $Value) { return $null }
    $double = [double]$Value
    if ([double]::IsNaN($double) -or [double]::IsInfinity($double)) { return $null }
    return [math]::Round($double, $Digits)
}

function Get-Median {
    param($Values)
    $arr = @($Values | Where-Object { $null -ne $_ } | ForEach-Object { [double]$_ })
    if ($arr.Count -eq 0) { return $null }
    $sorted = @($arr | Sort-Object)
    $n = $sorted.Count
    if (($n % 2) -eq 1) { return [double]$sorted[[int][math]::Floor($n / 2)] }
    return ([double]$sorted[($n / 2) - 1] + [double]$sorted[($n / 2)]) / 2.0
}

function Get-Pct {
    param([double[]]$Values, [double]$P)
    if ($null -eq $Values -or $Values.Length -eq 0) { return $null }
    $v = [FoliaPerfNative]::Percentile($Values, $P)
    if ([double]::IsNaN($v)) { return $null }
    return [double]$v
}

function Format-Num {
    param($Value, [string]$Pattern = '0.00')
    if ($null -eq $Value) { return 'n/a' }
    return ([double]$Value).ToString($Pattern, [System.Globalization.CultureInfo]::InvariantCulture)
}

function Get-FreeTcpPort {
    $listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = ([System.Net.IPEndPoint]$listener.LocalEndpoint).Port
    $listener.Stop()
    return $port
}

function Read-TomlLite {
    param([string]$Path)
    $sections = @{}
    $sections[''] = @{}
    $current = ''
    foreach ($raw in (Get-Content -LiteralPath $Path -Encoding UTF8)) {
        $line = $raw.Trim()
        if ($line.Length -eq 0 -or $line.StartsWith('#')) { continue }
        if ($line -match '^\[(.+)\]$') {
            $current = $Matches[1].Trim()
            if (-not $sections.ContainsKey($current)) { $sections[$current] = @{} }
            continue
        }
        $m = [regex]::Match($line, '^([A-Za-z0-9_]+)\s*=\s*(.+?)\s*(?:#.*)?$')
        if (-not $m.Success) { continue }
        $key = $m.Groups[1].Value
        $text = $m.Groups[2].Value.Trim()
        $value = $text
        if ($text -match '^(true|false)$') { $value = ($text -eq 'true') }
        elseif ($text -match '^[-+]?\d+$') { $value = [long]$text }
        elseif ($text -match '^[-+]?\d*\.\d+$') { $value = [double]$text }
        else { $value = $text.Trim('"').Trim("'") }
        if (-not $sections.ContainsKey($current)) { $sections[$current] = @{} }
        $sections[$current][$key] = $value
    }
    return $sections
}

# ---------------------------------------------------------------------------
# HTTP / debug API
# ---------------------------------------------------------------------------

function Invoke-Debug {
    param(
        [string]$Method = 'GET',
        [string]$Path = '/api/debug/ui-state',
        [string]$Body = $null,
        [int]$Timeout = 10
    )
    $uri = "$script:DebugBase$Path"
    $headers = @{ 'X-Folia-Debug-Token' = $script:DebugToken }
    if ($Method -eq 'POST') {
        return Invoke-RestMethod -Uri $uri -Method Post -Body $Body -ContentType 'application/json' -Headers $headers -TimeoutSec $Timeout -UseBasicParsing
    }
    return Invoke-RestMethod -Uri $uri -Method Get -Headers $headers -TimeoutSec $Timeout -UseBasicParsing
}

function Set-Scene {
    param([hashtable]$Patch)
    $body = $Patch | ConvertTo-Json -Compress
    Invoke-Debug -Method 'POST' -Path '/api/debug/scene' -Body $body -Timeout 10 | Out-Null
}

function Wait-Until {
    param(
        [scriptblock]$Condition,
        [int]$TimeoutSec,
        [string]$What,
        [int]$PollMs = 100
    )
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    while ((Get-Date) -lt $deadline) {
        try {
            if ($script:Proc -and $script:Proc.HasExited) {
                throw "app exited (code $($script:Proc.ExitCode)) while waiting for $What"
            }
        } catch {
            if ($_.Exception.Message -like 'app exited*') { throw }
        }
        try {
            $result = & $Condition
            if ($result) { return $result }
        } catch {
        }
        try { $null = [FoliaPerfNative]::TickKeepAwake() } catch {
        }
        Start-Sleep -Milliseconds $PollMs
    }
    throw "timed out after ${TimeoutSec}s waiting for $What"
}

function Go-Screen {
    param([string]$Nav, [string]$Expected)
    Set-Scene @{ nav = $Nav }
    return (Wait-Until -What "nav $Nav -> $Expected" -TimeoutSec 30 -PollMs 50 -Condition {
            $ui = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 3
            if ($ui.nav -eq $Expected) { return $ui }
            return $false
        })
}

function Wait-IdleSettled {
    # Wait until the surface has stopped drawing frames and reports not
    # animating. A fixed sleep is not enough: the Collection entrance cascade
    # runs for several seconds after the first navigation.
    param([int]$TimeoutSec = 25)
    $null = Ensure-Window
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    while ((Get-Date) -lt $deadline) {
        if ($script:Proc.HasExited) { throw "app exited (code $($script:Proc.ExitCode)) while settling idle" }
        $p1 = $null
        $p2 = $null
        try { $p1 = Invoke-Debug -Method 'GET' -Path '/api/debug/perf' -Timeout 5 } catch {
        }
        Start-Sleep -Milliseconds 1200
        try { $p2 = Invoke-Debug -Method 'GET' -Path '/api/debug/perf' -Timeout 5 } catch {
        }
        try { $ui = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 5 } catch { $ui = $null }
        if ($null -ne $p1 -and $null -ne $p2 -and $null -ne $ui -and
            ([long]$p1.frames_total -eq [long]$p2.frames_total) -and
            (-not [bool]$ui.animating) -and (-not [bool]$ui.occluded)) {
            return $ui
        }
    }
    return (Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 5)
}

function Ensure-Window {
    param([int]$TimeoutSec = 20)
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    $last = $null
    while ((Get-Date) -lt $deadline) {
        if ($script:Proc.HasExited) { throw "app exited (code $($script:Proc.ExitCode)) while ensuring its window" }
        $null = ConvertFrom-Json ([FoliaPerfNative]::BringToFront([uint32]$script:AppPid))
        try { $ui = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 3 } catch { $ui = $null }
        if ($null -ne $ui) {
            $last = $ui
            if ($ui.visible -and -not $ui.occluded) { return $ui }
        }
        Start-Sleep -Milliseconds 400
    }
    $v = if ($null -ne $last) { $last.visible } else { $null }
    $o = if ($null -ne $last) { $last.occluded } else { $null }
    throw "app window never became visible and unoccluded (visible=$v occluded=$o)"
}

function Wait-DebugApi {
    param([int]$TimeoutSec = 60)
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    while ((Get-Date) -lt $deadline) {
        if ($script:Proc.HasExited) { throw "app exited (code $($script:Proc.ExitCode)) before the debug API came up" }
        try {
            $version = Invoke-Debug -Method 'GET' -Path '/api/debug/version' -Timeout 2
            if ($null -ne $version -and $version.app) { return $version }
        } catch {
        }
        Start-Sleep -Milliseconds 50
    }
    throw "debug API did not answer within ${TimeoutSec}s"
}

function Wait-FirstFrameLine {
    param([string]$Path, [int]$TimeoutSec = 60)
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    while ((Get-Date) -lt $deadline) {
        if ($script:Proc.HasExited) { throw "app exited (code $($script:Proc.ExitCode)) before drawing a frame" }
        $text = [FoliaPerfNative]::ReadShared($Path)
        if ($text.Length -gt 0) {
            $index = $text.IndexOf("`n")
            if ($index -ge 0) {
                $line = $text.Substring(0, $index).Trim()
                if ($line.Length -gt 0) { return $line }
            }
        }
        Start-Sleep -Milliseconds 5
    }
    throw "no RUNE_FRAME_LOG line appeared within ${TimeoutSec}s (is the binary built with rune's frame-profile feature?)"
}

function Wait-FirstFrameLineTraced {
    param([string]$Path, [long]$SpawnNs, [int]$TimeoutSec = 60)
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    $trace = New-Object System.Collections.ArrayList
    while ((Get-Date) -lt $deadline) {
        if ($script:Proc.HasExited) { throw "app exited (code $($script:Proc.ExitCode)) before drawing a frame" }
        $line = $null
        $text = [FoliaPerfNative]::ReadShared($Path)
        if ($text.Length -gt 0) {
            $index = $text.IndexOf("`n")
            if ($index -ge 0) {
                $candidate = $text.Substring(0, $index).Trim()
                if ($candidate.Length -gt 0) { $line = $candidate }
            }
        }
        try {
            $s = Get-TreeSample
            [void]$trace.Add([ordered]@{
                    elapsed_ms = Round-OrNull (([double]$s.ns - [double]$SpawnNs) / 1000000.0) 1
                    private_mb = Round-OrNull ($s.private_bytes / 1MB) 2
                    cpu_ms = Round-OrNull ($s.cpu_100ns / 10000.0) 1
                })
        } catch {
        }
        if ($null -ne $line) { return [pscustomobject]@{ Line = $line; Trace = $trace } }
        Start-Sleep -Milliseconds 250
    }
    throw "no RUNE_FRAME_LOG line appeared within ${TimeoutSec}s"
}

# ---------------------------------------------------------------------------
# Process tree sampling
# ---------------------------------------------------------------------------

function Get-TreeSample {
    param([long]$Ns = 0)
    try { $null = [FoliaPerfNative]::TickKeepAwake() } catch {
    }
    if ($Ns -eq 0) { $Ns = [FoliaPerfNative]::NowNs() }
    $raw = [FoliaPerfNative]::SampleTree([uint32]$script:AppPid)
    $obj = ConvertFrom-Json $raw
    if (-not $obj.ok) { throw "process tree sample failed: $($obj.error)" }
    $pws = $null
    if ([int]$obj.pws_missing -eq 0) { $pws = [double]$obj.sum.private_working_set_bytes }
    $pids = @()
    $names = @()
    $procs = @()
    foreach ($p in $obj.processes) { $pids += [int]$p.pid }
    foreach ($p in $obj.processes) { $names += [string]$p.name }
    foreach ($p in $obj.processes) {
        $procs += [pscustomobject]@{
            pid = [int]$p.pid
            name = [string]$p.name
            private_bytes = [double]$p.private_bytes
            cpu_100ns = [double]$p.cpu_100ns
        }
    }
    return [pscustomobject]@{
        ns = $Ns
        private_bytes = [double]$obj.sum.private_bytes
        working_set_bytes = [double]$obj.sum.working_set_bytes
        private_working_set_bytes = $pws
        cpu_100ns = [double]$obj.sum.cpu_100ns
        count = [int]$obj.count
        skipped = [int]$obj.skipped
        pids = $pids
        names = $names
        procs = $procs
    }
}

function Get-GpuForPids {
    param([int[]]$Pids)
    if ($script:GpuOptional) {
        # CI runners may have no GPU counters (or a WARP adapter): skip the
        # performance-counter probes completely so the workflow needs only
        # stock Windows PowerShell/cmdlets and never depends on a local
        # GPU/driver counter provider.
        return [ordered]@{ gpu_available = $false; gpu_dedicated_mb = $null; gpu_shared_mb = $null; gpu_instances = 0 }
    }
    $available = $false
    $dedicated = $null
    $shared = $null
    $instances = 0
    if ($null -eq $Pids) { $Pids = @() }
    if ($Pids.Count -eq 0) {
        return [ordered]@{ gpu_available = $false; gpu_dedicated_mb = $null; gpu_shared_mb = $null; gpu_instances = 0 }
    }
    try {
        $counter = Get-Counter '\GPU Process Memory(*)\Dedicated Usage' -ErrorAction Stop
        $samples = @($counter.CounterSamples)
        if ($samples.Count -gt 0) {
            $sum = 0.0
            foreach ($sample in $samples) {
                $m = [regex]::Match($sample.InstanceName, '^pid_(\d+)_')
                if ($m.Success) {
                    $p = [int]$m.Groups[1].Value
                    if ($Pids -contains $p) {
                        $sum += [double]$sample.CookedValue
                        $instances++
                    }
                }
            }
            $dedicated = $sum
            $available = $true
        }
    } catch {
        $available = $false
    }
    if ($available) {
        try {
            $counter2 = Get-Counter '\GPU Process Memory(*)\Shared Usage' -ErrorAction Stop
            $sum2 = 0.0
            foreach ($sample in @($counter2.CounterSamples)) {
                $m = [regex]::Match($sample.InstanceName, '^pid_(\d+)_')
                if ($m.Success) {
                    if ($Pids -contains [int]$m.Groups[1].Value) { $sum2 += [double]$sample.CookedValue }
                }
            }
            $shared = $sum2
        } catch {
            $shared = $null
        }
    }
    return [ordered]@{
        gpu_available = $available
        gpu_dedicated_mb = if ($available) { Round-OrNull ($dedicated / 1MB) 2 } else { $null }
        gpu_shared_mb = if ($null -ne $shared) { Round-OrNull ($shared / 1MB) 2 } else { $null }
        gpu_instances = $instances
    }
}

function Summarize-Samples {
    param($Samples)
    $n = $Samples.Count
    $private = @($Samples | ForEach-Object { [double]$_.private_bytes })
    $workingSet = @($Samples | ForEach-Object { [double]$_.working_set_bytes })
    $pwsAll = @($Samples | ForEach-Object { $_.private_working_set_bytes })
    $pwsValid = @($pwsAll | Where-Object { $null -ne $_ } | ForEach-Object { [double]$_ })
    $counts = @($Samples | ForEach-Object { [int]$_.count })
    $cpuPcts = New-Object System.Collections.Generic.List[double]
    for ($i = 1; $i -lt $n; $i++) {
        $dt = [double]($Samples[$i].ns - $Samples[$i - 1].ns)
        if ($dt -gt 0) {
            $dc = [double]($Samples[$i].cpu_100ns - $Samples[$i - 1].cpu_100ns)
            $cpuPcts.Add($dc * 10000.0 / $dt)
        }
    }
    $totalDt = [double]($Samples[$n - 1].ns - $Samples[0].ns)
    $totalDc = [double]($Samples[$n - 1].cpu_100ns - $Samples[0].cpu_100ns)
    $cpuMean = if ($totalDt -gt 0) { $totalDc * 10000.0 / $totalDt } else { 0.0 }
    $privateMax = ($private | Measure-Object -Maximum).Maximum
    $pwsMedian = $null
    if ($pwsAll.Count -eq $n -and $n -gt 0) {
        $pwsMedian = Round-OrNull ((Get-Median $pwsValid) / 1MB) 2
    }
    $cpuMax = $null
    $cpuP95 = $null
    if ($cpuPcts.Count -gt 0) {
        $cpuMax = Round-OrNull (($cpuPcts | Measure-Object -Maximum).Maximum) 3
        $cpuP95 = Round-OrNull (Get-Pct $cpuPcts.ToArray() 0.95) 3
    }
    $cpuByName = [ordered]@{}
    $privateByName = [ordered]@{}
    if ($n -gt 1 -and $totalDt -gt 0) {
        $firstCpu = @{}
        $lastCpu = @{}
        $lastPrivate = @{}
        foreach ($p in $Samples[0].procs) {
            $name = [string]$p.name
            if (-not $firstCpu.ContainsKey($name)) { $firstCpu[$name] = 0.0 }
            $firstCpu[$name] += [double]$p.cpu_100ns
        }
        foreach ($p in $Samples[$n - 1].procs) {
            $name = [string]$p.name
            if (-not $lastCpu.ContainsKey($name)) { $lastCpu[$name] = 0.0 }
            if (-not $lastPrivate.ContainsKey($name)) { $lastPrivate[$name] = 0.0 }
            $lastCpu[$name] += [double]$p.cpu_100ns
            $lastPrivate[$name] += [double]$p.private_bytes
        }
        foreach ($name in $lastCpu.Keys) {
            $before = if ($firstCpu.ContainsKey($name)) { $firstCpu[$name] } else { 0.0 }
            $delta = $lastCpu[$name] - $before
            $cpuByName[$name] = Round-OrNull ($delta * 10000.0 / $totalDt) 3
            $privateByName[$name] = Round-OrNull ($lastPrivate[$name] / 1MB) 2
        }
    }
    return [ordered]@{
        private_mb_median = Round-OrNull ((Get-Median $private) / 1MB) 2
        private_mb_peak = Round-OrNull ($privateMax / 1MB) 2
        private_working_set_mb_median = $pwsMedian
        working_set_mb_median = Round-OrNull ((Get-Median $workingSet) / 1MB) 2
        process_count_median = Round-OrNull (Get-Median $counts) 2
        process_names = (@($Samples | ForEach-Object { $_.names } | Sort-Object -Unique) -join ',')
        cpu_pct_by_process = $cpuByName
        private_mb_by_process = $privateByName
        skipped_samples = @($Samples | Where-Object { $_.skipped -gt 0 }).Count
        samples = $n
        cpu_pct_mean = Round-OrNull $cpuMean 3
        cpu_pct_p95 = $cpuP95
        cpu_pct_max = $cpuMax
    }
}

# ---------------------------------------------------------------------------
# Frame log parsing
# ---------------------------------------------------------------------------

function Read-FrameLog {
    param([string]$Path)
    $text = [FoliaPerfNative]::ReadShared($Path)
    $ts = New-Object System.Collections.Generic.List[long]
    $totals = New-Object System.Collections.Generic.List[long]
    $anim = New-Object System.Collections.Generic.List[int]
    foreach ($raw in ($text -split "`n")) {
        $line = $raw.Trim()
        if ($line.Length -eq 0) { continue }
        $m = [regex]::Match($line, '"t":(\d+)')
        if (-not $m.Success) { continue }
        $t = [long]$m.Groups[1].Value
        $mt = [regex]::Match($line, '"total":(\d+)')
        $total = 0L
        if ($mt.Success) { $total = [long]$mt.Groups[1].Value }
        $ma = [regex]::Match($line, '"animating":(true|false)')
        $flag = 0
        if ($ma.Success -and $ma.Groups[1].Value -eq 'true') { $flag = 1 }
        $ts.Add($t)
        $totals.Add($total)
        $anim.Add($flag)
    }
    return [pscustomobject]@{
        T = $ts.ToArray()
        Total = $totals.ToArray()
        Anim = $anim.ToArray()
    }
}

function Get-FrameStats {
    param($FrameData, [long]$StartNs, [long]$EndNs)
    $ts = New-Object System.Collections.Generic.List[double]
    $totals = New-Object System.Collections.Generic.List[double]
    $animCount = 0
    $count = $FrameData.T.Length
    for ($i = 0; $i -lt $count; $i++) {
        $t = $FrameData.T[$i]
        if ($t -ge $StartNs -and $t -le $EndNs) {
            $ts.Add([double]$t)
            $totals.Add([double]$FrameData.Total[$i] / 1000000.0)
            if ($FrameData.Anim[$i] -eq 1) { $animCount++ }
        }
    }
    $n = $ts.Count
    $duration = [double]($EndNs - $StartNs) / 1000000000.0
    if ($duration -le 0) { $duration = 1.0 }
    if ($n -eq 0) {
        return [ordered]@{
            frames_count = 0
            fps = 0.0
            frame_interval_ms_p50 = $null
            frame_interval_ms_p95 = $null
            frame_interval_ms_p99 = $null
            frame_total_ms_p50 = $null
            frame_total_ms_p95 = $null
            frame_total_ms_p99 = $null
            animating_frames = 0
        }
    }
    $sorted = $ts.ToArray()
    [Array]::Sort($sorted)
    $intervals = New-Object System.Collections.Generic.List[double]
    for ($i = 1; $i -lt $sorted.Length; $i++) {
        $intervals.Add(($sorted[$i] - $sorted[$i - 1]) / 1000000.0)
    }
    $intervalArray = $intervals.ToArray()
    $totalArray = $totals.ToArray()
    return [ordered]@{
        frames_count = $n
        fps = Round-OrNull ($n / $duration) 2
        frame_interval_ms_p50 = Round-OrNull (Get-Pct $intervalArray 0.50) 2
        frame_interval_ms_p95 = Round-OrNull (Get-Pct $intervalArray 0.95) 2
        frame_interval_ms_p99 = Round-OrNull (Get-Pct $intervalArray 0.99) 2
        frame_total_ms_p50 = Round-OrNull (Get-Pct $totalArray 0.50) 2
        frame_total_ms_p95 = Round-OrNull (Get-Pct $totalArray 0.95) 2
        frame_total_ms_p99 = Round-OrNull (Get-Pct $totalArray 0.99) 2
        animating_frames = $animCount
    }
}

# ---------------------------------------------------------------------------
# Fixtures and profile
# ---------------------------------------------------------------------------

function New-AudioFixtures {
    param([string]$Directory, [int]$Seconds)
    New-Item -ItemType Directory -Force -Path $Directory | Out-Null
    $wav = Join-Path $Directory 'perf-fixture-220hz.wav'
    $lrc = Join-Path $Directory 'perf-fixture-220hz.lrc'
    $expectedBytes = [long]$Seconds * 44100 * 2 + 44
    $needWav = $true
    if (Test-Path -LiteralPath $wav) {
        if ((Get-Item -LiteralPath $wav).Length -eq $expectedBytes) { $needWav = $false }
    }
    if ($needWav) {
        $null = [FoliaPerfNative]::WriteSineWav($wav, $Seconds, 44100, 220.0, 0.05)
    }
    $lines = New-Object System.Collections.Generic.List[string]
    $lines.Add('[ti:Perf Fixture 220Hz]')
    $lines.Add('[ar:Folia Perfbench]')
    $count = [int]($Seconds / 2)
    for ($i = 1; $i -le $count; $i++) {
        $sec = ($i - 1) * 2
        $mm = [int][math]::Floor($sec / 60)
        $ss = $sec % 60
        $stamp = ('{0:00}:{1:00}.00' -f $mm, $ss)
        $lines.Add("[$stamp]Synthetic perf fixture line $('{0:00}' -f $i) for the 220 hertz tone")
    }
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($lrc, ($lines -join "`n") + "`n", $utf8)
    return $wav
}

function New-IsolatedProfile {
    param([string]$Root, [string]$Device = '')
    $config = Join-Path $Root 'config'
    New-Item -ItemType Directory -Force -Path $config | Out-Null
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    $general = @"
schema_version = 3
language = "en"
home_tab = "local"
auto_check_update = false
"@
    [System.IO.File]::WriteAllText((Join-Path $config 'general.toml'), $general, $utf8)
    # The built-in online music sources are network-backed: account/feed reads
    # and cover downloads make memory, CPU and startup vary with the network
    # and would contaminate the navigation leak and idle samples. This
    # measurement profile is local-first: mod system and built-in sources are
    # switched off (supported settings, no app code change); local playback,
    # lyrics, visualizer, home/library and wall remain fully active.
    $desktop = @"
schema_version = 3
mod_system_enabled = false
mod_community_enabled = false
"@
    [System.IO.File]::WriteAllText((Join-Path $config 'desktop.toml'), $desktop, $utf8)
    $mods = @"
schema_version = 1
sources_onboarding = "done"

[builtin.netease]
enabled = false
[builtin.kugou]
enabled = false
[builtin.qq]
enabled = false
[builtin.bodian]
enabled = false
[builtin.qishui]
enabled = false
[builtin.ytm]
enabled = false
[builtin.spotify]
enabled = false
[builtin.apple-music]
enabled = false
[builtin.fnmusic]
enabled = false
[builtin.lxmusic]
enabled = false

[source_states]
netease = "disabled"
kugou = "disabled"
qq = "disabled"
bodian = "disabled"
ytm = "disabled"
qishui = "disabled"
navidrome = "disabled"
spotify = "disabled"
appleMusic = "disabled"
fnmusic = "disabled"
lxmusic = "disabled"
"@
    [System.IO.File]::WriteAllText((Join-Path $config 'mods.toml'), $mods, $utf8)
    $sources = @"
schema_version = 3
enabled = []
scripts = []
custom_only = false
"@
    [System.IO.File]::WriteAllText((Join-Path $config 'sources.toml'), $sources, $utf8)
    if (-not [string]::IsNullOrWhiteSpace($Device)) {
        $audio = @"
schema_version = 5
output_device = "$($Device.Replace('\', '\\').Replace('"', '\"'))"
"@
        [System.IO.File]::WriteAllText((Join-Path $config 'audio.toml'), $audio, $utf8)
    }
}

# ---------------------------------------------------------------------------
# App lifecycle
# ---------------------------------------------------------------------------

function Stop-App {
    if ($null -eq $script:Proc) { return }
    $pidToKill = $script:AppPid
    try {
        if (-not $script:Proc.HasExited) {
            try {
                Invoke-Debug -Method 'POST' -Path '/api/debug/tray' -Body '{"menu":"quit"}' -Timeout 3 | Out-Null
            } catch {
            }
            try { [void]$script:Proc.WaitForExit(3000) } catch {
            }
            if (-not $script:Proc.HasExited) {
                [void][FoliaPerfNative]::KillTree([uint32]$pidToKill)
                try { [void]$script:Proc.WaitForExit(5000) } catch {
                }
            }
        }
    } finally {
        $script:Proc = $null
        $script:AppPid = 0
    }
}

function Start-App {
    param([string]$ExePath, [string]$ProfileRoot, [string]$FrameLog, [int]$DebugPort, [string]$InstanceId)
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $ExePath
    $info.WorkingDirectory = (Split-Path -Parent $ExePath)
    $info.UseShellExecute = $false
    # Do not force a fresh hidden console (CreateNoWindow): a console-subsystem
    # child with CREATE_NO_WINDOW spawns its own conhost.exe, which shows up as
    # an extra process in the measured tree and can stall process start on a
    # busy desktop. Inheriting the harness console avoids both.
    $info.CreateNoWindow = $false

    $names = @('FOLIA_HOME', 'FOLIA_DEBUG_API', 'FOLIA_DEBUG_PORT', 'FOLIA_DEBUG_TOKEN', 'FOLIA_INSTANCE_ID', 'RUNE_FRAME_LOG', 'FOLIA_LOG')
    $saved = @{}
    foreach ($name in $names) { $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process') }
    try {
        [Environment]::SetEnvironmentVariable('FOLIA_HOME', $ProfileRoot, 'Process')
        [Environment]::SetEnvironmentVariable('FOLIA_DEBUG_API', '1', 'Process')
        [Environment]::SetEnvironmentVariable('FOLIA_DEBUG_PORT', [string]$DebugPort, 'Process')
        [Environment]::SetEnvironmentVariable('FOLIA_DEBUG_TOKEN', $script:DebugToken, 'Process')
        [Environment]::SetEnvironmentVariable('FOLIA_INSTANCE_ID', $InstanceId, 'Process')
        [Environment]::SetEnvironmentVariable('RUNE_FRAME_LOG', $FrameLog, 'Process')
        [Environment]::SetEnvironmentVariable('FOLIA_LOG', $script:AppLogLevel, 'Process')
        $process = [System.Diagnostics.Process]::Start($info)
        $spawnNs = [FoliaPerfNative]::NowNs()
    } finally {
        foreach ($name in $names) {
            [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process')
        }
    }
    if ($null -eq $process) { throw 'failed to start the app process' }
    $script:Proc = $process
    $script:AppPid = $process.Id
    return $spawnNs
}

# ---------------------------------------------------------------------------
# Scenarios
# ---------------------------------------------------------------------------

function Measure-MemoryWindow {
    param([double]$Seconds = 3.0, [int]$IntervalMs = 400)
    $samples = New-Object System.Collections.ArrayList
    $startNs = [FoliaPerfNative]::NowNs()
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    do {
        [void]$samples.Add((Get-TreeSample))
        if ([DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds $IntervalMs }
    } while ([DateTime]::UtcNow -lt $deadline)
    $endNs = [FoliaPerfNative]::NowNs()
    return [pscustomobject]@{
        StartNs = [long]$startNs
        EndNs = [long]$endNs
        Samples = $samples
    }
}

function Summarize-MemoryWindow {
    param($Window)
    $summary = Summarize-Samples -Samples $Window.Samples
    return [ordered]@{
        private_mb_median = $summary.private_mb_median
        private_working_set_mb_median = $summary.private_working_set_mb_median
        working_set_mb_median = $summary.working_set_mb_median
        process_count_median = $summary.process_count_median
    }
}

function Measure-Timed {
    param([string]$Name, [double]$Seconds, [scriptblock]$Prepare)
    & $Prepare
    $null = Ensure-Window
    if ($script:WarmupSeconds -gt 0) { Start-Sleep -Seconds $script:WarmupSeconds }
    # Confirm visibility without re-raising the window right before the
    # measurement window: a fresh z-order change can wake the occlusion
    # watcher and show up as CPU noise in a short window.
    $uiStart = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 10
    if ($uiStart.occluded -or -not $uiStart.visible) {
        $uiStart = Ensure-Window
        Start-Sleep -Seconds 1
        $uiStart = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 10
    }
    $perfStart = Invoke-Debug -Method 'GET' -Path '/api/debug/perf' -Timeout 10
    Start-Sleep -Milliseconds 250
    $samples = New-Object System.Collections.ArrayList
    [void]$samples.Add((Get-TreeSample))
    $iterations = [int][math]::Round($Seconds)
    for ($i = 0; $i -lt $iterations; $i++) {
        Start-Sleep -Milliseconds 1000
        [void]$samples.Add((Get-TreeSample))
    }
    $uiEnd = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 10
    $perfEnd = Invoke-Debug -Method 'GET' -Path '/api/debug/perf' -Timeout 10
    $allPids = @()
    foreach ($s in $samples) { $allPids += $s.pids }
    $allPids = @($allPids | Select-Object -Unique)
    $gpu = Get-GpuForPids -Pids ([int[]]$allPids)

    $summary = Summarize-Samples -Samples $samples
    $record = [ordered]@{
        name = $Name
        window_start_ns = [long]$samples[0].ns
        window_end_ns = [long]$samples[$samples.Count - 1].ns
        duration_seconds = Round-OrNull ([double]($samples[$samples.Count - 1].ns - $samples[0].ns) / 1000000000.0) 2
    }
    foreach ($key in $summary.Keys) { $record[$key] = $summary[$key] }
    $record['app_private_mb_start'] = Round-OrNull ([double]$perfStart.private_bytes / 1MB) 2
    $record['app_private_mb_end'] = Round-OrNull ([double]$perfEnd.private_bytes / 1MB) 2
    $record['app_working_set_mb_end'] = Round-OrNull ([double]$perfEnd.working_set_bytes / 1MB) 2
    $record['app_frames_delta'] = [long]$perfEnd.frames_total - [long]$perfStart.frames_total
    $record['presents_delta'] = [long]$perfEnd.presents_total - [long]$perfStart.presents_total
    $record['app_frame_ms_p50'] = Round-OrNull $perfEnd.frame_ms_p50 2
    $record['app_frame_ms_p95'] = Round-OrNull $perfEnd.frame_ms_p95 2
    $record['app_frame_ms_p99'] = Round-OrNull $perfEnd.frame_ms_p99 2
    $record['ui_nav_start'] = $uiStart.nav
    $record['ui_nav_end'] = $uiEnd.nav
    $record['occluded_end'] = $uiEnd.occluded
    $record['visible_end'] = $uiEnd.visible
    $record['animating_end'] = $uiEnd.animating
    $record['playback_state_end'] = if ($null -ne $uiEnd.playback) { $uiEnd.playback.state } else { $null }
    $record['lyrics_lines_end'] = if ($null -ne $uiEnd.lyrics) { [int]$uiEnd.lyrics.lines } else { $null }
    $record['collection_rows_end'] = [int]$uiEnd.collection_rows
    $record['engine_available'] = ($null -ne $uiEnd.engine_diag)
    foreach ($key in $gpu.Keys) { $record[$key] = $gpu[$key] }
    return $record
}

function Measure-NavigationLeak {
    $screens = @(
        @{ nav = 'collection'; expected = 'Collection' },
        @{ nav = 'lattice'; expected = 'Lattice' },
        @{ nav = 'player'; expected = 'Player' }
    )
    try { Set-Scene @{ seek = 0 } } catch {
    }
    $null = Go-Screen 'player' 'Player'
    $navPlayback = 'playing'
    if (-not $script:NavKeepPlaying) {
        # Isolate navigation allocations from continuous visualizer
        # animation: pause the transport for the leak loop.
        $navPlayback = 'paused'
        Set-Scene @{ play = $false }
        $null = Wait-Until -What 'playback Paused before navigation loop' -TimeoutSec 30 -PollMs 50 -Condition {
            $ui = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 3
            if ($null -ne $ui.playback -and $ui.playback.state -eq 'Paused') { return $ui }
            return $false
        }
    }
    # Warm-up rounds absorb one-time navigation caches (layout/text/wall) so
    # the measured growth is the steady-state navigation cost, not the first
    # visit to each surface.
    for ($i = 0; $i -lt 5; $i++) {
        foreach ($screen in $screens) {
            Set-Scene @{ nav = $screen.nav }
            Start-Sleep -Milliseconds $script:NavDwellMs
        }
    }
    if ($script:WarmupSeconds -gt 0) { Start-Sleep -Seconds 2 }
    $null = Wait-Until -What 'nav Player before navigation baseline' -TimeoutSec 30 -PollMs 50 -Condition {
        $ui = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 3
        if ($ui.nav -eq 'Player') { return $ui }
        return $false
    }
    $null = Ensure-Window
    $perfStart = Invoke-Debug -Method 'GET' -Path '/api/debug/perf' -Timeout 10
    $baseline = Measure-MemoryWindow -Seconds $script:BaselineSeconds -IntervalMs 400
    $baseSummary = Summarize-MemoryWindow $baseline
    $loopStartNs = [long]$baseline.StartNs

    $roundSamples = New-Object System.Collections.ArrayList
    for ($round = 1; $round -le $script:NavRounds; $round++) {
        foreach ($screen in $screens) {
            Set-Scene @{ nav = $screen.nav }
            Start-Sleep -Milliseconds $script:NavDwellMs
        }
        $sample = Get-TreeSample
        [void]$roundSamples.Add([ordered]@{
                round = $round
                elapsed_seconds = Round-OrNull ([double]($sample.ns - $loopStartNs) / 1000000000.0) 2
                private_mb = Round-OrNull ($sample.private_bytes / 1MB) 2
                private_working_set_mb = if ($null -ne $sample.private_working_set_bytes) { Round-OrNull ($sample.private_working_set_bytes / 1MB) 2 } else { $null }
            })
    }
    $null = Wait-Until -What 'nav Player after navigation loop' -TimeoutSec 30 -PollMs 50 -Condition {
        $ui = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 3
        if ($ui.nav -eq 'Player') { return $ui }
        return $false
    }
    $post = Measure-MemoryWindow -Seconds $script:BaselineSeconds -IntervalMs 400
    $postSummary = Summarize-MemoryWindow $post
    $loopEndNs = [long]$post.EndNs
    $perfEnd = Invoke-Debug -Method 'GET' -Path '/api/debug/perf' -Timeout 10
    $uiEnd = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 10
    $allPids = @()
    foreach ($s in $post.Samples) { $allPids += $s.pids }
    $allPids = @($allPids | Select-Object -Unique)
    $gpu = Get-GpuForPids -Pids ([int[]]$allPids)

    $growthPrivate = $null
    $growthPws = $null
    $growthWs = $null
    if ($null -ne $postSummary.private_mb_median -and $null -ne $baseSummary.private_mb_median) {
        $growthPrivate = Round-OrNull ($postSummary.private_mb_median - $baseSummary.private_mb_median) 2
    }
    if ($null -ne $postSummary.private_working_set_mb_median -and $null -ne $baseSummary.private_working_set_mb_median) {
        $growthPws = Round-OrNull ($postSummary.private_working_set_mb_median - $baseSummary.private_working_set_mb_median) 2
    }
    if ($null -ne $postSummary.working_set_mb_median -and $null -ne $baseSummary.working_set_mb_median) {
        $growthWs = Round-OrNull ($postSummary.working_set_mb_median - $baseSummary.working_set_mb_median) 2
    }

    $record = [ordered]@{
        name = 'navigation_loop'
        rounds = $script:NavRounds
        switches = $script:NavRounds * 3
        dwell_ms = $script:NavDwellMs
        playback_during_loop = $navPlayback
        window_start_ns = $loopStartNs
        window_end_ns = $loopEndNs
        duration_seconds = Round-OrNull ([double]($loopEndNs - $loopStartNs) / 1000000000.0) 2
        baseline_private_mb_median = $baseSummary.private_mb_median
        baseline_private_working_set_mb_median = $baseSummary.private_working_set_mb_median
        baseline_working_set_mb_median = $baseSummary.working_set_mb_median
        post_private_mb_median = $postSummary.private_mb_median
        post_private_working_set_mb_median = $postSummary.private_working_set_mb_median
        post_working_set_mb_median = $postSummary.working_set_mb_median
        private_growth_mb = $growthPrivate
        private_working_set_growth_mb = $growthPws
        working_set_growth_mb = $growthWs
        app_private_mb_start = Round-OrNull ([double]$perfStart.private_bytes / 1MB) 2
        app_private_mb_end = Round-OrNull ([double]$perfEnd.private_bytes / 1MB) 2
        app_frames_delta = [long]$perfEnd.frames_total - [long]$perfStart.frames_total
        presents_delta = [long]$perfEnd.presents_total - [long]$perfStart.presents_total
        ui_nav_end = $uiEnd.nav
        occluded_end = $uiEnd.occluded
        visible_end = $uiEnd.visible
        playback_state_end = if ($null -ne $uiEnd.playback) { $uiEnd.playback.state } else { $null }
        round_samples = $roundSamples.ToArray()
    }
    foreach ($key in $gpu.Keys) { $record[$key] = $gpu[$key] }
    return $record
}

function Prepare-Library {
    param([string]$FixturesDir)
    $ui = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 5
    if ([int]$ui.collection_rows -gt 0) { return 'already-present' }
    $folder = $FixturesDir.Replace('\', '/')
    Set-Scene @{ import_folder = $folder }
    # The scan completes on a worker thread. The app's strict-zero idle
    # runtime does not draw a frame for a bare completion wake, and the
    # ui-state probe is only refreshed from `view`, so nudge the collection
    # surface while waiting: the re-entered entrance motion asks for frames,
    # the transport poll drains the scan slot, and the snapshot updates.
    $deadline = (Get-Date).AddSeconds(180)
    while ((Get-Date) -lt $deadline) {
        if ($script:Proc.HasExited) { throw "app exited (code $($script:Proc.ExitCode)) while waiting for folder import" }
        $u = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 3
        if ([int]$u.collection_rows -gt 0) { return 'imported' }
        try { Set-Scene @{ nav = 'collection' } } catch {
        }
        Start-Sleep -Milliseconds 250
    }
    throw 'timed out after 180s waiting for library rows after folder import'
}

function Wait-ForQuiet {
    # Importing a fixture starts background library/analysis work. Wait for
    # two consecutive quiet windows so an idle measurement is not polluted by
    # that one-shot job.
    param([double]$ThresholdPct = 0.4, [int]$TimeoutSec = 90)
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    $streak = 0
    do {
        $a = Get-TreeSample
        Start-Sleep -Seconds 2
        $b = Get-TreeSample
        $dt = [double]($b.ns - $a.ns)
        $pct = 0.0
        if ($dt -gt 0) { $pct = ([double]($b.cpu_100ns - $a.cpu_100ns) * 10000.0) / $dt }
        if ($pct -lt $ThresholdPct) {
            $streak++
            if ($streak -ge 2) { return $pct }
        } else {
            $streak = 0
        }
    } while ((Get-Date) -lt $deadline)
    return -1.0
}

function Complete-ScenarioFrames {
    param($RunResult, $FrameData)
    foreach ($key in @('idle_home', 'playing_home', 'player_visualizer', 'navigation_loop')) {
        $sc = $RunResult.scenarios[$key]
        if ($null -eq $sc) { continue }
        $startNs = [long]$sc.window_start_ns
        $endNs = [long]$sc.window_end_ns
        $stats = Get-FrameStats -FrameData $FrameData -StartNs $startNs -EndNs $endNs
        foreach ($statKey in $stats.Keys) { $sc[$statKey] = $stats[$statKey] }
        $sc.Remove('window_start_ns')
        $sc.Remove('window_end_ns')
    }
}

# ---------------------------------------------------------------------------
# One run
# ---------------------------------------------------------------------------

function Invoke-Run {
    param(
        [int]$Run,
        [string]$WorkDirectory,
        [string]$ProfilesRoot,
        [string]$FixturesDir
    )
    $runDir = Join-Path $WorkDirectory "run$Run"
    New-Item -ItemType Directory -Force -Path $runDir | Out-Null
    $profile = Join-Path $ProfilesRoot "run$Run"
    New-IsolatedProfile -Root $profile -Device $script:AudioDevice
    $frameLog = Join-Path $runDir 'frames.jsonl'
    if (Test-Path -LiteralPath $frameLog) { Remove-Item -LiteralPath $frameLog -Force }
    $debugPort = if ($script:FixedPort -gt 0) { $script:FixedPort } else { Get-FreeTcpPort }
    $instanceId = "perf-$PID-$Run"
    $script:DebugBase = "http://127.0.0.1:$debugPort"

    try {
        [FoliaPerfNative]::ForceMonitorOn()
        $null = [FoliaPerfNative]::TickKeepAwake()
        Start-Sleep -Milliseconds 800
        $spawnNs = Start-App -ExePath $script:ExePath -ProfileRoot $profile -FrameLog $frameLog -DebugPort $debugPort -InstanceId $instanceId
        $startupTrace = $null
        if ($script:StartupTrace) {
            $traced = Wait-FirstFrameLineTraced -Path $frameLog -SpawnNs $spawnNs -TimeoutSec 60
            $firstLine = $traced.Line
            $startupTrace = $traced.Trace
        } else {
            $firstLine = Wait-FirstFrameLine -Path $frameLog -TimeoutSec 60
        }
        $first = ConvertFrom-Json $firstLine
        $firstEntryMs = (([double]$first.t) - [double]$spawnNs) / 1000000.0
        $firstPresentMs = (([double]$first.t) + [double]$first.total - [double]$spawnNs) / 1000000.0
        $version = Wait-DebugApi -TimeoutSec 60
        if ($null -eq $script:AppVersion) { $script:AppVersion = $version }
        $null = Ensure-Window
        Start-Sleep -Milliseconds 800
        $libraryMode = Prepare-Library -FixturesDir $FixturesDir
        $quietPct = Wait-ForQuiet -ThresholdPct 0.4 -TimeoutSec 90
        $ui = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 5
        # The engine now opens lazily on the first play/seek intent (or an
        # auto-playing restored session); a null engine_diag at startup is
        # expected. Availability is read again at the end of playing_home.
        $engineAtStartup = ($null -ne $ui.engine_diag)

        Write-Host ("  run {0}: cold start {1} ms, library {2}, engine {3}" -f $Run, (Format-Num $firstPresentMs '0.0'), $libraryMode, $(if ($engineAtStartup) { 'eager' } else { 'lazy' }))
        if ($null -ne $startupTrace -and $startupTrace.Count -gt 1) {
            $firstSample = $startupTrace[0]
            $lastSample = $startupTrace[$startupTrace.Count - 1]
            $traceMs = [double]$lastSample.elapsed_ms - [double]$firstSample.elapsed_ms
            $traceCpuMs = [double]$lastSample.cpu_ms - [double]$firstSample.cpu_ms
            $traceCpuPct = if ($traceMs -gt 0) { $traceCpuMs / $traceMs * 100.0 } else { 0.0 }
            Write-Host ("  startup trace: {0} samples over {1} ms, app cpu {2} ms ({3}%), private {4} -> {5} MB" -f $startupTrace.Count, (Format-Num $traceMs '0'), (Format-Num $traceCpuMs '0'), (Format-Num $traceCpuPct '0.0'), (Format-Num $firstSample.private_mb), (Format-Num $lastSample.private_mb))
        }

        $scenarios = [ordered]@{}

        $scenarios['idle_home'] = Measure-Timed -Name 'idle_home' -Seconds $script:DurationSeconds -Prepare {
            $null = Go-Screen 'collection' 'Collection'
            $null = Wait-IdleSettled -TimeoutSec 30
            $null = Wait-ForQuiet -ThresholdPct 0.4 -TimeoutSec 60
        }
        $scenarios['idle_home']['library_mode'] = $libraryMode
        Write-Host ("  idle_home: private {0} MB, pws {1} MB, cpu {2}%, frames {3}" -f (Format-Num $scenarios['idle_home'].private_mb_median), (Format-Num $scenarios['idle_home'].private_working_set_mb_median), (Format-Num $scenarios['idle_home'].cpu_pct_mean '0.000'), $scenarios['idle_home'].app_frames_delta)

        $scenarios['playing_home'] = Measure-Timed -Name 'playing_home' -Seconds $script:DurationSeconds -Prepare {
            $null = Go-Screen 'collection' 'Collection'
            # play_local activates the track; the explicit play intent also
            # starts the mock seam when no audio output device exists (CI
            # runners), where resume_playback still records Playing.
            Set-Scene @{ play_local = 0; play = $true }
            $null = Wait-Until -What 'playback Playing' -TimeoutSec 60 -PollMs 100 -Condition {
                $u = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 3
                if ($u.playback.state -eq 'Playing') { return $u }
                return $false
            }
            # With the lazy engine, give the audio output a moment to land so
            # the playing sample includes the real decoder/out buffers when a
            # device exists. A headless runner has no engine: continue with
            # the mock seam after the bounded wait and record that in
            # engine_available.
            $engineDeadline = (Get-Date).AddSeconds(10)
            while ((Get-Date) -lt $engineDeadline) {
                $u = Invoke-Debug -Method 'GET' -Path '/api/debug/ui-state' -Timeout 3
                if ($null -ne $u.engine_diag) { break }
                Start-Sleep -Milliseconds 100
            }
            Start-Sleep -Milliseconds 700
            $u = Go-Screen 'collection' 'Collection'
            if ($u.playback.state -ne 'Playing') {
                Set-Scene @{ play = $true }
                Start-Sleep -Milliseconds 500
                $u = Go-Screen 'collection' 'Collection'
            }
            if ($u.playback.state -ne 'Playing') { throw 'playback did not stay Playing on the home surface' }
        }
        Write-Host ("  playing_home: private {0} MB, pws {1} MB, cpu {2}%, frames {3}" -f (Format-Num $scenarios['playing_home'].private_mb_median), (Format-Num $scenarios['playing_home'].private_working_set_mb_median), (Format-Num $scenarios['playing_home'].cpu_pct_mean '0.000'), $scenarios['playing_home'].app_frames_delta)

        $scenarios['player_visualizer'] = Measure-Timed -Name 'player_visualizer' -Seconds $script:DurationSeconds -Prepare {
            $u = Go-Screen 'player' 'Player'
            if ($u.playback.state -ne 'Playing') {
                Set-Scene @{ play = $true }
                Start-Sleep -Milliseconds 500
                $u = Go-Screen 'player' 'Player'
            }
            if ($u.playback.state -ne 'Playing') { throw 'playback did not stay Playing on the player surface' }
        }
        Write-Host ("  player_visualizer: private {0} MB, pws {1} MB, cpu {2}%, frames {3}" -f (Format-Num $scenarios['player_visualizer'].private_mb_median), (Format-Num $scenarios['player_visualizer'].private_working_set_mb_median), (Format-Num $scenarios['player_visualizer'].cpu_pct_mean '0.000'), $scenarios['player_visualizer'].app_frames_delta)

        $scenarios['navigation_loop'] = Measure-NavigationLeak
        Write-Host ("  navigation_loop: growth {0} MB private ({1} MB pws), frames {2}" -f (Format-Num $scenarios['navigation_loop'].private_growth_mb), (Format-Num $scenarios['navigation_loop'].private_working_set_growth_mb), $scenarios['navigation_loop'].app_frames_delta)

        Stop-App
        $frameData = Read-FrameLog -Path $frameLog
        $engineAvailable = [bool]$scenarios['playing_home']['engine_available']
        $script:EngineAvailable = $engineAvailable
        $runResult = [ordered]@{
            run = $Run
            profile_root = $profile
            frame_log = $frameLog
            cold_start_ms = Round-OrNull $firstPresentMs 2
            cold_start_entry_ms = Round-OrNull $firstEntryMs 2
            cold_start_method = 'QPC nanoseconds: first frame-profile log line (t + total) minus Process.Start return'
            library_mode = $libraryMode
            quiet_cpu_pct_after_import = Round-OrNull $quietPct 3
            engine_available = $engineAvailable
            engine_available_at_startup = $engineAtStartup
            default_output_device = if ($null -ne $ui) { $ui.output_device } else { $null }
            output_devices = if ($null -ne $ui -and $ui.output_devices) { @([string]$ui.output_devices -split "`n") } else { @() }
            startup_trace = if ($null -ne $startupTrace) { $startupTrace.ToArray() } else { $null }
            scenarios = $scenarios
        }
        Complete-ScenarioFrames -RunResult $runResult -FrameData $frameData
        return $runResult
    } finally {
        Stop-App
    }
}

# ---------------------------------------------------------------------------
# Aggregation, budgets, report
# ---------------------------------------------------------------------------

function Get-ScenarioMedians {
    param($Runs, [string]$Scenario, [string[]]$Keys)
    $values = @{}
    foreach ($key in $Keys) { $values[$key] = @() }
    foreach ($run in $Runs) {
        $sc = $run.scenarios[$Scenario]
        if ($null -eq $sc) { continue }
        foreach ($key in $Keys) {
            if ($sc.Contains($key)) {
                $value = $sc[$key]
                if ($null -ne $value) { $values[$key] += $value }
            }
        }
    }
    $result = [ordered]@{}
    foreach ($key in $Keys) {
        $result[$key] = Round-OrNull (Get-Median $values[$key]) 3
    }
    return $result
}

function Get-HostInfo {
    $os = $null
    try {
        $o = Get-CimInstance Win32_OperatingSystem -ErrorAction Stop
        $os = "$($o.Caption) $($o.Version)"
    } catch {
        $os = [System.Environment]::OSVersion.VersionString
    }
    $memoryGb = $null
    try {
        $cs = Get-CimInstance Win32_ComputerSystem -ErrorAction Stop
        $memoryGb = [math]::Round([double]$cs.TotalPhysicalMemory / 1GB, 1)
    } catch {
        $memoryGb = $null
    }
    $gpu = $null
    try {
        $gpu = @(Get-CimInstance Win32_VideoController -ErrorAction Stop | ForEach-Object { $_.Name })
    } catch {
        $gpu = $null
    }
    return [ordered]@{
        os = $os
        cpu_identifier = $env:PROCESSOR_IDENTIFIER
        logical_processors = $env:NUMBER_OF_PROCESSORS
        memory_gb = $memoryGb
        gpu = $gpu
        computer = $env:COMPUTERNAME
    }
}

function Build-Markdown {
    param($Report)
    $sb = New-Object System.Text.StringBuilder
    $null = $sb.AppendLine('# Folia performance budget report')
    $null = $sb.AppendLine('')
    $null = $sb.AppendLine("- Generated: $($Report.generated_at)")
    $null = $sb.AppendLine("- Exe: ``$($Report.exe)`` (sha256 ``$($Report.exe_sha256)``)")
    $null = $sb.AppendLine("- App: $($Report.app.app) / rune $($Report.app.framework_version) / build $($Report.app.build)")
    $null = $sb.AppendLine("- Runs: $($Report.runs_requested) (median across runs; each run median over its 1s samples)")
    $null = $sb.AppendLine("- Locale: $($Report.locale); isolated profile via FOLIA_HOME; update check disabled")
    $null = $sb.AppendLine("- Host: $($Report.host.os); $($Report.host.cpu_identifier); $($Report.host.logical_processors) logical CPUs; $($Report.host.memory_gb) GB RAM")
    $null = $sb.AppendLine('')
    $null = $sb.AppendLine('## Budget gate')
    $null = $sb.AppendLine('')
    $null = $sb.AppendLine('| Check | Measured (median of runs) | Budget | Verdict |')
    $null = $sb.AppendLine('|---|---:|---:|---|')
    foreach ($check in $Report.budget_check.checks) {
        $measured = if ($check.unit -eq 'MB') { Format-Num $check.measured '0.00' } elseif ($check.unit -eq 'ms') { Format-Num $check.measured '0.0' } else { Format-Num $check.measured '0.000' }
        $budget = if ($check.unit -eq 'MB') { Format-Num $check.budget '0' } elseif ($check.unit -eq 'ms') { Format-Num $check.budget '0' } else { Format-Num $check.budget '0.000' }
        $verdict = if ($check.passed) { 'PASS' } else { 'FAIL' }
        if ($Report.skip_gate) { $verdict = "$verdict (gate skipped)" }
        $null = $sb.AppendLine("| $($check.id) | $measured $($check.unit) | <= $budget $($check.unit) | $verdict |")
    }
    $null = $sb.AppendLine('')
    $null = $sb.AppendLine('## Scenario medians across runs')
    $null = $sb.AppendLine('')
    $null = $sb.AppendLine('| Scenario | Private (commit) MB | Private working set MB | Working set MB | CPU % mean | Frames | FPS | Frame interval p50/p95/p99 ms | Frame work p50/p95/p99 ms | GPU dedicated MB |')
    $null = $sb.AppendLine('|---|---:|---:|---:|---:|---:|---:|---|---|---:|')
    foreach ($name in @('idle_home', 'playing_home', 'player_visualizer')) {
        $m = $Report.medians[$name]
        $intervals = "$(Format-Num $m.frame_interval_ms_p50)/$(Format-Num $m.frame_interval_ms_p95)/$(Format-Num $m.frame_interval_ms_p99)"
        $totals = "$(Format-Num $m.frame_total_ms_p50)/$(Format-Num $m.frame_total_ms_p95)/$(Format-Num $m.frame_total_ms_p99)"
        $null = $sb.AppendLine("| $name | $(Format-Num $m.private_mb_median) | $(Format-Num $m.private_working_set_mb_median) | $(Format-Num $m.working_set_mb_median) | $(Format-Num $m.cpu_pct_mean '0.000') | $(Format-Num $m.frames_count '0') | $(Format-Num $m.fps) | $intervals | $totals | $(Format-Num $m.gpu_dedicated_mb) |")
    }
    $null = $sb.AppendLine('')
    $null = $sb.AppendLine('## Cold start and navigation leak')
    $null = $sb.AppendLine('')
    $null = $sb.AppendLine('| Metric | Median across runs | Budget |')
    $null = $sb.AppendLine('|---|---:|---:|')
    $null = $sb.AppendLine("| Cold start to first drawn frame (ms) | $(Format-Num $Report.medians.cold_start_ms '0.0') | <= $(Format-Num $Report.budgets.cold_start_ms '0') |")
    $nav = $Report.medians.navigation_loop
    $null = $sb.AppendLine("| Navigation private growth (MB) | $(Format-Num $nav.private_growth_mb) | <= $(Format-Num $Report.budgets.leak_growth_mb '0') |")
    $null = $sb.AppendLine("| Navigation private working set growth (MB) | $(Format-Num $nav.private_working_set_growth_mb) | informational |")
    $null = $sb.AppendLine("| Navigation working set growth (MB) | $(Format-Num $nav.working_set_growth_mb) | informational |")
    $null = $sb.AppendLine("| Navigation baseline -> post private (MB) | $(Format-Num $nav.baseline_private_mb_median) -> $(Format-Num $nav.post_private_mb_median) | informational |")
    $null = $sb.AppendLine('')
    $null = $sb.AppendLine('## Per-run values')
    $null = $sb.AppendLine('')
    $null = $sb.AppendLine('| Run | Cold ms | Idle private MB | Idle CPU % | Playing private MB | Player private MB | Player CPU % | Nav growth MB |')
    $null = $sb.AppendLine('|---:|---:|---:|---:|---:|---:|---:|---:|')
    foreach ($run in $Report.runs) {
        $idle = $run.scenarios.idle_home
        $playing = $run.scenarios.playing_home
        $player = $run.scenarios.player_visualizer
        $nav = $run.scenarios.navigation_loop
        $null = $sb.AppendLine("| $($run.run) | $(Format-Num $run.cold_start_ms '0.0') | $(Format-Num $idle.private_mb_median) | $(Format-Num $idle.cpu_pct_mean '0.000') | $(Format-Num $playing.private_mb_median) | $(Format-Num $player.private_mb_median) | $(Format-Num $player.cpu_pct_mean '0.000') | $(Format-Num $nav.private_growth_mb) |")
    }
    $null = $sb.AppendLine('')
    $null = $sb.AppendLine('## Notes')
    $null = $sb.AppendLine('')
    $null = $sb.AppendLine('- Private = private bytes / commit (Win32 PagefileUsage), summed over the app process tree; the same quantity `/api/debug/perf` calls `private_bytes`. Private working set and working set are sampled alongside.')
    $null = $sb.AppendLine('- CPU % = process-tree kernel+user CPU time divided by wall time, as a percentage of one logical core.')
    $null = $sb.AppendLine('- Frame intervals and frame work come from the rune frame-profile log (`RUNE_FRAME_LOG`), nearest-rank percentiles.')
    $null = $sb.AppendLine('- GPU memory comes from the Windows `GPU Process Memory` performance counters, matched to tree PIDs; it is optional and never gates a run.')
    $null = $sb.AppendLine('- Scenario definitions: idle_home = Collection (library/home) surface paused; playing_home = fixture playing with Collection visible; player_visualizer = fixture playing on Player (lyrics + visualizer); navigation_loop = 20 rounds Collection -> Lattice -> Player.')
    $null = $sb.AppendLine("- Engine available: $($Report.engine_available); GPU optional mode: $($Report.gpu_optional); gate skipped: $($Report.skip_gate)")
    $null = $sb.AppendLine('')
    return $sb.ToString()
}

# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------

$exitCode = 0
$fatal = $null
$workRootCreated = $false
$report = $null
$outJson = $null
$outMd = $null

try {
    if ([string]::IsNullOrWhiteSpace($script:ExePath)) {
        if ($env:CARGO_TARGET_DIR) {
            $script:ExePath = Join-Path $env:CARGO_TARGET_DIR 'release\folia-app-rune.exe'
        } else {
            $script:ExePath = Join-Path $script:RepoRoot 'target\release\folia-app-rune.exe'
        }
    }
    if (-not (Test-Path -LiteralPath $script:ExePath)) {
        throw "release executable not found: $($script:ExePath). Build it with: cargo build --release -p folia-app-rune --bin folia-app-rune"
    }
    $script:ExePath = (Resolve-Path -LiteralPath $script:ExePath).Path

    if ([string]::IsNullOrWhiteSpace($script:BudgetsFile)) { $script:BudgetsFile = Join-Path $script:RepoRoot 'perf-budgets.toml' }
    if (-not (Test-Path -LiteralPath $script:BudgetsFile)) { throw "budgets file not found: $($script:BudgetsFile)" }
    if ([string]::IsNullOrWhiteSpace($script:OutDirectory)) { $script:OutDirectory = Join-Path $script:RepoRoot 'perf-results' }
    New-Item -ItemType Directory -Force -Path $script:OutDirectory | Out-Null
    $script:OutDirectory = (Resolve-Path -LiteralPath $script:OutDirectory).Path

    $toml = Read-TomlLite -Path $script:BudgetsFile
    if (-not $toml.ContainsKey('budgets')) { throw "perf-budgets.toml has no [budgets] section" }
    $budgets = $toml['budgets']
    foreach ($required in @('idle_private_mb', 'playing_private_mb', 'idle_cpu_pct', 'leak_growth_mb', 'cold_start_ms')) {
        if (-not $budgets.ContainsKey($required)) { throw "perf-budgets.toml [budgets] is missing $required" }
    }

    if ([string]::IsNullOrWhiteSpace($script:WorkDirectory)) {
        $script:WorkDirectory = Join-Path $env:TEMP ("folia-perfbench-" + (Get-Date -Format 'yyyyMMdd-HHmmss') + "-$PID")
    }
    if (-not (Test-Path -LiteralPath $script:WorkDirectory)) {
        New-Item -ItemType Directory -Force -Path $script:WorkDirectory | Out-Null
        $workRootCreated = $true
    }
    $script:WorkDirectory = (Resolve-Path -LiteralPath $script:WorkDirectory).Path
    $fixturesDir = Join-Path $script:WorkDirectory 'fixtures'
    $profilesRoot = Join-Path $script:WorkDirectory 'profiles'

    $fixtureWav = New-AudioFixtures -Directory $fixturesDir -Seconds $script:FixtureSeconds
    $fixtureLrc = [System.IO.Path]::ChangeExtension($fixtureWav, '.lrc')
    [FoliaPerfNative]::StartKeepAwake()
    [FoliaPerfNative]::ForceMonitorOn()
    Start-Sleep -Seconds 2

    Write-Host "Folia perfbench"
    Write-Host "  exe:      $($script:ExePath)"
    Write-Host "  budgets:  $($script:BudgetsFile)"
    Write-Host "  work:     $($script:WorkDirectory)"
    Write-Host "  fixtures: $fixtureWav ($($script:FixtureSeconds)s sine 220Hz, + .lrc)"
    Write-Host "  runs=$Runs duration=${DurationSeconds}s navRounds=$($script:NavRounds) dwellMs=$($script:NavDwellMs)"

    if (-not $script:SkipPreflight) {
        # One discarded launch: wakes a powered-off monitor, warms the OS file
        # cache, driver shader cache and Defender's first-scan cost, so the
        # three measured cold starts reflect a normal warm-disk launch instead
        # of a first-ever page-in (and none of them is the wake-up run).
        $preRoot = Join-Path $profilesRoot 'preflight'
        New-IsolatedProfile -Root $preRoot -Device $script:AudioDevice
        $preFrameLog = Join-Path $script:WorkDirectory 'preflight-frames.jsonl'
        if (Test-Path -LiteralPath $preFrameLog) { Remove-Item -LiteralPath $preFrameLog -Force }
        $prePort = Get-FreeTcpPort
        $script:DebugBase = "http://127.0.0.1:$prePort"
        [FoliaPerfNative]::ForceMonitorOn()
        Start-Sleep -Milliseconds 500
        $preSpawn = Start-App -ExePath $script:ExePath -ProfileRoot $preRoot -FrameLog $preFrameLog -DebugPort $prePort -InstanceId "perf-$PID-pre"
        $preLine = Wait-FirstFrameLine -Path $preFrameLog -TimeoutSec 60
        $preFirst = ConvertFrom-Json $preLine
        $preMs = (([double]$preFirst.t + [double]$preFirst.total) - [double]$preSpawn) / 1000000.0
        try { $null = Wait-DebugApi -TimeoutSec 30 } catch {
        }
        Stop-App
        Write-Host ("  preflight: cold start {0} ms (discarded; wakes the display and warms OS/driver caches)" -f (Format-Num $preMs '0.0'))
        Start-Sleep -Milliseconds 500
    }

    $runResults = @()
    for ($run = 1; $run -le $Runs; $run++) {
        $result = Invoke-Run -Run $run -WorkDirectory $script:WorkDirectory -ProfilesRoot $profilesRoot -FixturesDir $fixturesDir
        $runResults += $result
    }

    $timedKeys = @(
        'private_mb_median', 'private_mb_peak', 'private_working_set_mb_median', 'working_set_mb_median',
        'cpu_pct_mean', 'cpu_pct_p95', 'cpu_pct_max', 'process_count_median', 'skipped_samples',
        'app_private_mb_start', 'app_private_mb_end', 'app_working_set_mb_end', 'presents_delta', 'app_frames_delta',
        'lyrics_lines_end', 'collection_rows_end',
        'frames_count', 'fps', 'frame_interval_ms_p50', 'frame_interval_ms_p95', 'frame_interval_ms_p99',
        'frame_total_ms_p50', 'frame_total_ms_p95', 'frame_total_ms_p99', 'animating_frames',
        'gpu_dedicated_mb', 'gpu_shared_mb', 'gpu_instances'
    )
    $navKeys = @(
        'rounds', 'switches', 'dwell_ms', 'duration_seconds',
        'baseline_private_mb_median', 'baseline_private_working_set_mb_median', 'baseline_working_set_mb_median',
        'post_private_mb_median', 'post_private_working_set_mb_median', 'post_working_set_mb_median',
        'private_growth_mb', 'private_working_set_growth_mb', 'working_set_growth_mb',
        'app_frames_delta', 'presents_delta',
        'frames_count', 'fps', 'frame_interval_ms_p50', 'frame_interval_ms_p95', 'frame_interval_ms_p99',
        'frame_total_ms_p50', 'frame_total_ms_p95', 'frame_total_ms_p99', 'animating_frames',
        'gpu_dedicated_mb', 'gpu_shared_mb', 'gpu_instances'
    )

    $medians = [ordered]@{}
    $medians['cold_start_ms'] = Round-OrNull (Get-Median @($runResults | ForEach-Object { $_.cold_start_ms })) 2
    $medians['cold_start_entry_ms'] = Round-OrNull (Get-Median @($runResults | ForEach-Object { $_.cold_start_entry_ms })) 2
    $medians['idle_home'] = Get-ScenarioMedians -Runs $runResults -Scenario 'idle_home' -Keys $timedKeys
    $medians['playing_home'] = Get-ScenarioMedians -Runs $runResults -Scenario 'playing_home' -Keys $timedKeys
    $medians['player_visualizer'] = Get-ScenarioMedians -Runs $runResults -Scenario 'player_visualizer' -Keys $timedKeys
    $medians['navigation_loop'] = Get-ScenarioMedians -Runs $runResults -Scenario 'navigation_loop' -Keys $navKeys

    $checks = @()
    $c1 = [ordered]@{
        id = 'idle_private_mb'
        label = 'Idle home private bytes (median of run medians)'
        measured = $medians.idle_home.private_mb_median
        budget = [double]$budgets.idle_private_mb
        unit = 'MB'
    }
    $c1['passed'] = ($null -ne $c1.measured) -and ($c1.measured -le $c1.budget)
    $checks += $c1
    $c2 = [ordered]@{
        id = 'playing_private_mb'
        label = 'Playing private bytes (median of run medians)'
        measured = $medians.playing_home.private_mb_median
        budget = [double]$budgets.playing_private_mb
        unit = 'MB'
    }
    $c2['passed'] = ($null -ne $c2.measured) -and ($c2.measured -le $c2.budget)
    $checks += $c2
    $c3 = [ordered]@{
        id = 'idle_cpu_pct'
        label = 'Idle home CPU % of one core (mean over 60s)'
        measured = $medians.idle_home.cpu_pct_mean
        budget = [double]$budgets.idle_cpu_pct
        unit = '%'
    }
    $c3['passed'] = ($null -ne $c3.measured) -and ($c3.measured -le $c3.budget)
    $checks += $c3
    $c4 = [ordered]@{
        id = 'leak_growth_mb'
        label = 'Private bytes growth over 20 navigation rounds'
        measured = $medians.navigation_loop.private_growth_mb
        budget = [double]$budgets.leak_growth_mb
        unit = 'MB'
    }
    $c4['passed'] = ($null -ne $c4.measured) -and ($c4.measured -le $c4.budget)
    $checks += $c4
    $c5 = [ordered]@{
        id = 'cold_start_ms'
        label = 'Cold start to first drawn frame'
        measured = $medians.cold_start_ms
        budget = [double]$budgets.cold_start_ms
        unit = 'ms'
    }
    $c5['passed'] = ($null -ne $c5.measured) -and ($c5.measured -le $c5.budget)
    $checks += $c5

    $allPassed = $true
    foreach ($check in $checks) { if (-not $check.passed) { $allPassed = $false } }

    $generated = (Get-Date).ToString('o')
    $exeHash = (Get-FileHash -LiteralPath $script:ExePath -Algorithm SHA256).Hash
    $report = [ordered]@{
        tool = 'folia-perfbench'
        schema = 1
        generated_at = $generated
        exe = $script:ExePath
        exe_sha256 = $exeHash
        exe_size_bytes = (Get-Item -LiteralPath $script:ExePath).Length
        app = $script:AppVersion
        runs_requested = $Runs
        duration_seconds = $DurationSeconds
        nav_rounds = $script:NavRounds
        nav_dwell_ms = $script:NavDwellMs
        fixture = [ordered]@{
            wav = $fixtureWav
            lrc = $fixtureLrc
            seconds = $script:FixtureSeconds
            sample_rate = 44100
            tone_hz = 220
            amplitude = 0.05
        }
        locale = 'en'
        profile_isolation = 'FOLIA_HOME=<work>/profiles/runN (config/data/cache under it)'
        host = Get-HostInfo
        budgets = $budgets
        optional = if ($toml.ContainsKey('optional')) { $toml['optional'] } else { @{} }
        gpu_optional = $script:GpuOptional
        skip_gate = $script:SkipGate
        engine_available = $script:EngineAvailable
        runs = $runResults
        medians = $medians
        budget_check = [ordered]@{
            passed = $allPassed
            checks = $checks
        }
    }

    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $outJson = Join-Path $script:OutDirectory "perf-$stamp.json"
    $outMd = Join-Path $script:OutDirectory "perf-$stamp.md"
    $json = $report | ConvertTo-Json -Depth 20
    [System.IO.File]::WriteAllText($outJson, $json, (New-Object System.Text.UTF8Encoding($false)))
    $markdown = Build-Markdown -Report $report
    [System.IO.File]::WriteAllText($outMd, $markdown, (New-Object System.Text.UTF8Encoding($false)))
    Copy-Item -LiteralPath $outJson -Destination (Join-Path $script:OutDirectory 'latest.json') -Force
    Copy-Item -LiteralPath $outMd -Destination (Join-Path $script:OutDirectory 'latest.md') -Force

    Write-Host ''
    Write-Host 'Budget gate:'
    foreach ($check in $checks) {
        $status = if ($check.passed) { 'PASS' } else { 'FAIL' }
        Write-Host ("  {0,-20} measured {1,10} {2}  budget <= {3} {4}  {5}" -f $check.id, (Format-Num $check.measured '0.000'), $check.unit, (Format-Num $check.budget '0.000'), $check.unit, $status)
    }
    Write-Host ''
    Write-Host "JSON: $outJson"
    Write-Host "MD:   $outMd"
    if (-not $allPassed -and -not $script:SkipGate) {
        $exitCode = 1
    }
} catch {
    $fatal = $_
    Write-Host "ERROR: $($_.Exception.Message)"
    Write-Host ("  at " + $_.InvocationInfo.PositionMessage)
    Write-Host ("  error id: " + $_.FullyQualifiedErrorId)
    Write-Host $_.ScriptStackTrace
    $exitCode = 2
    try { Stop-App } catch {
    }
} finally {
    try { Stop-App } catch {
    }
    try { [FoliaPerfNative]::StopKeepAwake() } catch {
    }
    if ($workRootCreated -and -not $KeepWork -and $exitCode -eq 0) {
        try { Remove-Item -LiteralPath $script:WorkDirectory -Recurse -Force -ErrorAction SilentlyContinue } catch {
        }
    } elseif ($exitCode -ne 0) {
        Write-Host "Work directory kept for inspection: $($script:WorkDirectory)"
    }
}

exit $exitCode
