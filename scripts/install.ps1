# Nebulon installer for Windows.
#
#   irm https://raw.githubusercontent.com/ktsrivastava29/nebulon/main/scripts/install.ps1 | iex
#
# Downloads the latest release from GitHub, verifies its SHA-256 checksum,
# installs it for the current user (no admin needed) and puts the `nebulon`
# command on your PATH. Set $env:NEBULON_VERSION = "v0.1.1" first to pin a version.
#
# Everything is inside one function that runs on the last line, so a
# partially downloaded script does nothing.

function Install-Nebulon {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'   # makes Invoke-WebRequest much faster on PowerShell 5.1
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $repo = 'ktsrivastava29/nebulon'
    $headers = @{ 'User-Agent' = 'nebulon-installer'; 'Accept' = 'application/vnd.github+json' }

    function Say($msg) { Write-Host "nebulon: $msg" }

    if (-not [Environment]::Is64BitOperatingSystem) { throw 'Nebulon needs 64-bit Windows.' }

    $api = if ($env:NEBULON_VERSION) { "https://api.github.com/repos/$repo/releases/tags/$($env:NEBULON_VERSION)" }
           else { "https://api.github.com/repos/$repo/releases/latest" }
    Say 'finding the latest release...'
    $rel = Invoke-RestMethod -Uri $api -Headers $headers

    $asset = $rel.assets | Where-Object { $_.name -like '*_x64-setup.exe' } | Select-Object -First 1
    $sums  = $rel.assets | Where-Object { $_.name -eq 'SHA256SUMS.txt' } | Select-Object -First 1
    if (-not $asset) { throw "release $($rel.tag_name) has no Windows installer" }
    if (-not $sums)  { throw "release $($rel.tag_name) has no SHA256SUMS.txt; refusing to install an unverified file" }
    foreach ($u in @($asset.browser_download_url, $sums.browser_download_url)) {
        if ($u -notmatch "^https://github\.com/$([regex]::Escape($repo))/releases/download/") { throw "unexpected download URL: $u" }
    }

    $dir = Join-Path ([IO.Path]::GetTempPath()) ("nebulon-install-" + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $dir | Out-Null
    try {
        $exe = Join-Path $dir $asset.name
        Say "downloading $($asset.name) ($([math]::Round($asset.size / 1MB, 1)) MB)..."
        Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $exe -Headers $headers -UseBasicParsing
        $sumText = (Invoke-WebRequest -Uri $sums.browser_download_url -Headers $headers -UseBasicParsing).Content
        if ($sumText -is [byte[]]) { $sumText = [Text.Encoding]::UTF8.GetString($sumText) }

        $line = ($sumText -split "`n") | Where-Object { $_ -match "^\s*([0-9a-fA-F]{64})\s+\*?$([regex]::Escape($asset.name))\s*$" } | Select-Object -First 1
        if (-not $line) { throw "no checksum listed for $($asset.name)" }
        $expected = ($line.Trim() -split '\s+')[0].ToLower()
        $actual = (Get-FileHash -Algorithm SHA256 -Path $exe).Hash.ToLower()
        if ($actual -ne $expected) { throw "checksum mismatch for $($asset.name): expected $expected, got $actual. Nothing was installed." }
        Say 'checksum verified'

        Say "installing Nebulon $($rel.tag_name) (per-user, no admin)..."
        $p = Start-Process -FilePath $exe -ArgumentList '/S' -Wait -PassThru
        if ($p.ExitCode -ne 0) { throw "installer exited with code $($p.ExitCode)" }
    } finally {
        Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
    }

    # Put the `nebulon` CLI on the user's PATH.
    $installDir = Join-Path $env:LOCALAPPDATA 'Nebulon'
    if (-not (Test-Path (Join-Path $installDir 'nebulon.exe'))) { throw "install finished but $installDir\nebulon.exe is missing" }
    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $parts = @($userPath -split ';' | Where-Object { $_ })
    if ($parts -notcontains $installDir) {
        [Environment]::SetEnvironmentVariable('Path', (($parts + $installDir) -join ';'), 'User')
        Say "added $installDir to your PATH (open a new terminal to use 'nebulon')"
    }
    if (($env:Path -split ';') -notcontains $installDir) { $env:Path = "$env:Path;$installDir" }

    if (-not (Get-Command claude -ErrorAction SilentlyContinue)) {
        Say "note: Claude Code ('claude') was not found on PATH. Install it first: https://docs.anthropic.com/en/docs/claude-code"
    }
    Say "done. Start Nebulon from the Start menu, or run: nebulon"
}

Install-Nebulon
