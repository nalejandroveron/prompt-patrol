$ErrorActionPreference = 'Stop'

# Prompt Patrol installer for Windows (x64)
# Usage:
#   irm https://github.com/nalejandroveron/prompt-patrol/releases/latest/download/prompt-patrol-installer.ps1 | iex

$Repo = if ($env:PROMPT_PATROL_REPO) { $env:PROMPT_PATROL_REPO } else { "nalejandroveron/prompt-patrol" }
$BinName = "prompt-patrol"
$InstallDir = if ($env:PROMPT_PATROL_INSTALL_DIR) { $env:PROMPT_PATROL_INSTALL_DIR } else { Join-Path $env:USERPROFILE ".local\bin" }
$Version = if ($env:PROMPT_PATROL_VERSION) { $env:PROMPT_PATROL_VERSION } else { "latest" }
$Target = "x86_64-pc-windows-msvc"

if ($Version -eq "latest") {
  $LatestUrl = "https://github.com/$Repo/releases/latest"
  $HeadResp = Invoke-WebRequest -Uri $LatestUrl -UseBasicParsing -Method Head
  $FinalUri = if ($HeadResp.BaseResponse.ResponseUri) {
    $HeadResp.BaseResponse.ResponseUri.AbsoluteUri
  } else {
    $HeadResp.BaseResponse.RequestMessage.RequestUri.AbsoluteUri
  }
  if (-not $FinalUri -or -not ($FinalUri -match '/tag/([^/]+)$')) {
    throw "Could not determine latest release tag from $LatestUrl"
  }
  $Tag = $Matches[1]
} else {
  $Tag = if ($Version.StartsWith("v")) { $Version } else { "v$Version" }
}

$Archive = "$BinName-$Tag-$Target.zip"
$BaseUrl = "https://github.com/$Repo/releases/download/$Tag"
$ArchiveUrl = "$BaseUrl/$Archive"
$ChecksumsUrl = "$BaseUrl/SHA256SUMS.txt"

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("prompt-patrol-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
  $ArchivePath = Join-Path $TmpDir $Archive
  Write-Host "Downloading $BinName $Tag ($Target)..."
  Invoke-WebRequest -Uri $ArchiveUrl -OutFile $ArchivePath

  try {
    $ChecksumsPath = Join-Path $TmpDir "SHA256SUMS.txt"
    Invoke-WebRequest -Uri $ChecksumsUrl -OutFile $ChecksumsPath
    $ExpectedLine = Select-String -Path $ChecksumsPath -Pattern ([regex]::Escape($Archive) + "$") | Select-Object -First 1
    if ($ExpectedLine) {
      $Expected = ($ExpectedLine.Line.Trim() -split '\s+')[0].ToLowerInvariant()
      $Actual = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
      if ($Actual -ne $Expected) {
        throw "SHA-256 mismatch for $Archive (expected $Expected, got $Actual)"
      }
    }
  } catch {
    if ($_.Exception.Message -like "SHA-256 mismatch*") { throw }
  }

  Expand-Archive -Path $ArchivePath -DestinationPath $TmpDir -Force
  New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
  Copy-Item -Path (Join-Path $TmpDir "$BinName.exe") -Destination (Join-Path $InstallDir "$BinName.exe") -Force

  Write-Host "Installed $BinName $Tag -> $(Join-Path $InstallDir "$BinName.exe")"
  if (-not ($env:PATH -split ';' | Where-Object { $_ -eq $InstallDir })) {
    Write-Host ""
    Write-Host "Note: $InstallDir is not on your PATH. Add it to your user Environment Variables."
  }
} finally {
  Remove-Item -Recurse -Force $TmpDir -ErrorAction SilentlyContinue
}
