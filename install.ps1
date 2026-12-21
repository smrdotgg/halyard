# Installs Halyard for this user and opens it. No administrator rights needed.
#
#   irm https://github.com/smrdotgg/halyard/releases/latest/download/install.ps1 | iex
#
# It goes into %LOCALAPPDATA%\Programs\Halyard, with a Start menu entry. Run it again to update.
# Set $env:HALYARD_VERSION = 'v0.1.0' for one release, $env:HALYARD_NO_OPEN = 1 to only install.

& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $repo = 'https://github.com/smrdotgg/halyard/releases'
    # The x64 build also runs on ARM, through Windows' own emulation.
    $file = 'halyard-windows-x64.zip'
    $from = if ($env:HALYARD_FROM) { $env:HALYARD_FROM } elseif ($env:HALYARD_VERSION) { "$repo/download/$env:HALYARD_VERSION" } else { "$repo/latest/download" }

    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("halyard-" + [Guid]::NewGuid())
    New-Item -ItemType Directory $tmp | Out-Null
    try {
        Write-Host 'Downloading Halyard'
        Invoke-WebRequest -UseBasicParsing "$from/$file" -OutFile "$tmp\$file"
        Invoke-WebRequest -UseBasicParsing "$from/SHA256SUMS" -OutFile "$tmp\SHA256SUMS"
        $want = Get-Content "$tmp\SHA256SUMS" | ForEach-Object { $h, $n = $_ -split '\s+\*?', 2; if ($n -eq $file) { $h } }
        $got = (Get-FileHash "$tmp\$file" -Algorithm SHA256).Hash
        if (-not $want -or $want -ne $got) { throw 'The download does not match its checksum.' }
        Expand-Archive "$tmp\$file" $tmp

        $dir = Join-Path $env:LOCALAPPDATA 'Programs\Halyard'
        $exe = Join-Path $dir 'halyard.exe'
        New-Item -ItemType Directory -Force $dir | Out-Null
        # Windows lets a running program be renamed, not replaced.
        Remove-Item "$dir\halyard.old.exe" -Force -ErrorAction SilentlyContinue
        if (Test-Path $exe) { Move-Item $exe "$dir\halyard.old.exe" -Force }
        Copy-Item "$tmp\halyard\*" $dir -Force
        Remove-Item "$dir\halyard.old.exe" -Force -ErrorAction SilentlyContinue

        $menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'Halyard.lnk'
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($menu)
        $link.TargetPath = $exe
        $link.WorkingDirectory = $env:USERPROFILE
        $link.Save()
        Write-Host "Installed $exe"
        if (-not $env:HALYARD_NO_OPEN) { Start-Process $exe }
    }
    finally {
        Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    }
}
