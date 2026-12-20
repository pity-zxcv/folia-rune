param(
    [string]$OutputDir = "",
    [string]$Ref = "native-cutover",
    [switch]$Force,
    [string]$CommitName = "Folia Rune",
    [string]$CommitEmail = "",
    [string]$PersonalPathPattern = "",
    [string]$LoopbackTokenPattern = '\bverify[_-]?token[0-9]{8}\b'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Invoke-Git {
    param(
        [Parameter(Mandatory = $true)][string]$Repository,
        [Parameter(Mandatory = $true)][string[]]$Arguments
    )
    $output = & git -C $Repository @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "git $($Arguments -join ' ') failed in ${Repository} with exit code $LASTEXITCODE"
    }
    return $output
}

function Test-PlaceholderSecret {
    param([string]$Text)
    return $Text -match '(?i)(example|sample|dummy|placeholder|fixture|redacted|change[-_]?me|your[-_ ]?(api|key|token|secret)|test[-_ ]?(api|key|token|secret)?|0123456789abcdef)'
}

function Get-RelativeDisplayPath {
    param(
        [Parameter(Mandatory = $true)][string]$Root,
        [Parameter(Mandatory = $true)][string]$Path
    )
    $rootPrefix = [System.IO.Path]::GetFullPath($Root).TrimEnd('\') + '\'
    if ($Path.StartsWith($rootPrefix, [System.StringComparison]::OrdinalIgnoreCase)) {
        return $Path.Substring($rootPrefix.Length)
    }
    return $Path
}

function Scan-PublicSnapshot {
    param([Parameter(Mandatory = $true)][string]$Root)

    $binaryExtensions = @(
        '.png', '.jpg', '.jpeg', '.gif', '.webp', '.ico', '.icns', '.zip', '.gz', '.xz', '.zst', '.7z',
        '.dll', '.exe', '.pdb', '.so', '.dylib', '.bin', '.dat', '.ttf', '.otf', '.woff', '.woff2',
        '.mp3', '.flac', '.wav', '.ogg', '.opus', '.m4a', '.aac', '.mp4', '.mkv', '.webm', '.pdf'
    )
    $personalPathRegex = if (-not [string]::IsNullOrWhiteSpace($PersonalPathPattern)) { $PersonalPathPattern } else {
@'
(?:(?i:[A-Za-z]:[\\/]Users[\\/])[^\\/\s"'<>`]+|(?<![A-Za-z0-9_./-])/(?:Users|home)/[^/\s"'<>`]+)
'@.Trim()
    }
    $secretPatterns = @(
        @{ Name = 'private-key'; Regex = '-{5}BEGIN [A-Z0-9 ]*PRIVATE KEY-{5}' },
        @{ Name = 'github-token'; Regex = '(?<![A-Za-z0-9_])(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})(?![A-Za-z0-9_])' },
        @{ Name = 'slack-token'; Regex = '(?<![A-Za-z0-9-])xox[baprs]-[A-Za-z0-9-]{10,}(?![A-Za-z0-9-])' },
        @{ Name = 'aws-access-key'; Regex = '(?<![A-Za-z0-9])(?:AKIA|ASIA)[0-9A-Z]{16}(?![A-Za-z0-9])' },
        @{ Name = 'google-api-key'; Regex = '(?<![A-Za-z0-9_-])AIza[0-9A-Za-z_-]{35}(?![A-Za-z0-9_-])' },
        @{ Name = 'known-loopback-token'; Regex = $LoopbackTokenPattern },
        @{ Name = 'assigned-secret'; Regex = '(?i)\b(?:api[_-]?key|secret|token|password|cookie)\s*[:=]\s*["'']([^"''\r\n]{16,})["'']' }
    )
    $quickFilter = '(?i)(PRIVATE KEY|gh[pousr]_|github_pat_|xox[baprs]-|AKIA|ASIA|AIza|verify[_-]?token|api[_-]?key|secret|token|password|cookie|[A-Z]:[\\/]Users[\\/]|/(?:Users|home)/)'
    $hits = New-Object System.Collections.Generic.List[object]
    $vendorPrefix = [System.IO.Path]::GetFullPath((Join-Path $Root 'vendor')).TrimEnd('\') + '\'
    $personalPathIgnore = @('/home/sectionContainer')

    foreach ($file in Get-ChildItem -LiteralPath $Root -Recurse -File -Force) {
        # Third-party vendored sources are excluded from the personal-path scan.
        if ($file.FullName.StartsWith($vendorPrefix, [System.StringComparison]::OrdinalIgnoreCase)) { continue }
        if ($file.Name -eq '.env' -or $file.Name -like '.env.*') {
            $hits.Add([pscustomobject]@{ Path = $file.FullName; Pattern = 'dotenv-file'; Line = 0 })
        }
        if ($binaryExtensions -contains $file.Extension.ToLowerInvariant()) { continue }
        if ($file.Length -gt 8MB) { continue }

        $reader = $null
        try {
            $reader = New-Object System.IO.StreamReader($file.FullName, [System.Text.Encoding]::UTF8, $true)
            $lineNumber = 0
            while ($null -ne ($line = $reader.ReadLine())) {
                $lineNumber += 1
                if (-not [regex]::IsMatch($line, $quickFilter)) { continue }
                foreach ($pattern in $secretPatterns) {
                    foreach ($match in [regex]::Matches($line, $pattern.Regex)) {
                        if ($pattern.Name -eq 'assigned-secret' -and $match.Groups.Count -gt 1 -and (Test-PlaceholderSecret $match.Groups[1].Value)) {
                            continue
                        }
                        if ($pattern.Name -eq 'assigned-secret' -and $match.Value -match '(?i)(public|repository|update|documentation)') {
                            continue
                        }
                        if ($pattern.Name -eq 'assigned-secret' -and $match.Groups[1].Value -match '(encodeURIComponent|location\.search|\{\{)') {
                            continue
                        }
                        $hits.Add([pscustomobject]@{ Path = $file.FullName; Pattern = $pattern.Name; Line = $lineNumber })
                    }
                }
                $personalHit = $false
                foreach ($match in [regex]::Matches($line, $personalPathRegex)) {
                    $ignored = $false
                    foreach ($allowed in $personalPathIgnore) {
                        if ($match.Value.StartsWith($allowed, [System.StringComparison]::Ordinal)) { $ignored = $true }
                    }
                    if (-not $ignored) { $personalHit = $true; break }
                }
                if ($personalHit) {
                    $hits.Add([pscustomobject]@{ Path = $file.FullName; Pattern = 'personal-path'; Line = $lineNumber })
                }
            }
        } catch [System.IO.IOException], [System.UnauthorizedAccessException], [System.Text.DecoderFallbackException] {
            continue
        } finally {
            if ($null -ne $reader) { $reader.Dispose() }
        }
    }

    if ($hits.Count -gt 0) {
        $shown = $hits | Select-Object -First 80
        foreach ($hit in $shown) {
            $relative = Get-RelativeDisplayPath -Root $Root -Path $hit.Path
            Write-Host "scan-hit ${relative}:$($hit.Line): $($hit.Pattern)"
        }
        throw "Public snapshot scan found $($hits.Count) potential secret or personal-path hit(s); refusing to commit it."
    }
}

$repo = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
if (-not (Test-Path -LiteralPath (Join-Path $repo '.git'))) {
    throw "The script must live inside the folia-rune repository; .git was not found at $repo"
}

if ([string]::IsNullOrWhiteSpace($OutputDir)) {
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $OutputDir = Join-Path ([System.IO.Path]::GetTempPath()) "folia-rune-public-snapshot-$stamp"
}
$OutputDir = [System.IO.Path]::GetFullPath($OutputDir)

if (Test-Path -LiteralPath $OutputDir) {
    if (-not $Force) {
        throw "Output directory already exists: $OutputDir. Choose a new directory or pass -Force."
    }
    Remove-Item -LiteralPath $OutputDir -Recurse -Force
}

$refCommit = Invoke-Git $repo @('rev-parse', '--verify', "$Ref^{commit}")
if ($LASTEXITCODE -ne 0) { throw "Could not resolve $Ref" }
$refCommit = ($refCommit | Select-Object -First 1).Trim()

$archive = Join-Path ([System.IO.Path]::GetTempPath()) ("folia-rune-public-" + [guid]::NewGuid().ToString('N') + '.zip')
try {
    Invoke-Git $repo @('archive', '--format=zip', "--output=$archive", $refCommit) | Out-Null
    New-Item -ItemType Directory -Path $OutputDir | Out-Null
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::ExtractToDirectory($archive, $OutputDir)

    # Internal migration/notes are not part of the public source snapshot.
    $internalDocs = Join-Path $OutputDir 'docs\internal'
    if (Test-Path -LiteralPath $internalDocs) {
        Remove-Item -LiteralPath $internalDocs -Recurse -Force
    }

    Scan-PublicSnapshot -Root $OutputDir

    Invoke-Git $OutputDir @('init') | Out-Null
    Invoke-Git $OutputDir @('symbolic-ref', 'HEAD', 'refs/heads/main') | Out-Null
    Invoke-Git $OutputDir @('add', '-A') | Out-Null
    if ([string]::IsNullOrWhiteSpace($CommitEmail)) {
        $CommitEmail = [string]$env:FOLIA_PUBLIC_COMMIT_EMAIL
    }
    if ([string]::IsNullOrWhiteSpace($CommitEmail)) {
        throw "Pass -CommitEmail or set FOLIA_PUBLIC_COMMIT_EMAIL; no author e-mail address is stored in the repository."
    }
    if ([string]::IsNullOrWhiteSpace($CommitName)) {
        $CommitName = if ($env:FOLIA_PUBLIC_COMMIT_NAME) { [string]$env:FOLIA_PUBLIC_COMMIT_NAME } else { "Folia Rune" }
    }
    Invoke-Git $OutputDir @(
        '-c', "user.name=$CommitName",
        '-c', "user.email=$CommitEmail",
        'commit',
        "--author=$CommitName <$CommitEmail>",
        '-m', 'Initial public release of Folia Rune'
    ) | Out-Null

    $commit = (Invoke-Git $OutputDir @('rev-parse', 'HEAD') | Select-Object -First 1).Trim()
    Write-Host "Public snapshot created at $OutputDir"
    Write-Host "Initial commit: $commit"
    Write-Host "Secret and personal-path scan: clean"
} finally {
    Remove-Item -LiteralPath $archive -Force -ErrorAction SilentlyContinue
}
