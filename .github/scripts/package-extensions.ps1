param(
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][ValidateSet('x86_64', 'arm64')][string]$Architecture,
    [Parameter(Mandatory)][string]$Daemon,
    [Parameter(Mandatory)][string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'
if ($Tag -notmatch '^v(\d+\.\d+\.\d+)(-alpha)?$') {
    throw "Invalid release tag: $Tag"
}
# Both extension manifests require a numeric version. Keep the full tag in each asset name.
$version = $Matches[1]
$preRelease = $Tag.EndsWith('-alpha')
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$daemonPath = (Resolve-Path -LiteralPath $Daemon).Path
$output = (New-Item -ItemType Directory -Force -Path $OutputDirectory).FullName
$stage = Join-Path ([System.IO.Path]::GetTempPath()) "operon-extensions-$([Guid]::NewGuid())"
$chromeStage = Join-Path $stage 'chrome'
$chromeApp = Join-Path $chromeStage 'apps/chrome'
$vsCodeStage = Join-Path $stage 'vscode'

# Preserve the layout consumed by the existing native messaging registration script.
New-Item -ItemType Directory -Force -Path "$chromeApp/bin","$chromeStage/scripts" | Out-Null
foreach ($entry in @('src', 'icons', 'native-host')) {
    Copy-Item -LiteralPath "$root/apps/chrome/$entry" -Destination $chromeApp -Recurse
}
Copy-Item -LiteralPath "$root/apps/ui/dist" -Destination "$chromeApp/ui" -Recurse
Copy-Item -LiteralPath $daemonPath -Destination "$chromeApp/bin/operon.exe"
Copy-Item -LiteralPath "$root/scripts/tools/register-chrome-host.mjs" -Destination "$chromeStage/scripts"
Copy-Item -LiteralPath "$root/LICENSE" -Destination $chromeStage
$chromeManifest = Get-Content -LiteralPath "$root/apps/chrome/manifest.json" -Raw | ConvertFrom-Json
$chromeManifest.version = $version
$chromeManifest | Add-Member -NotePropertyName version_name -NotePropertyValue $Tag.Substring(1) -Force
[System.IO.File]::WriteAllText("$chromeApp/manifest.json", ($chromeManifest | ConvertTo-Json -Depth 20))
Compress-Archive -Path "$chromeStage/*" -DestinationPath "$output/operon-chrome-$Tag-windows-$Architecture.zip"

# A platform-specific VSIX includes the daemon, compiled extension host, and shared webview.
New-Item -ItemType Directory -Force -Path "$vsCodeStage/bin" | Out-Null
foreach ($entry in @('out', 'media')) {
    Copy-Item -LiteralPath "$root/apps/vscode/$entry" -Destination $vsCodeStage -Recurse
}
Copy-Item -LiteralPath "$root/apps/ui/dist" -Destination "$vsCodeStage/ui" -Recurse
Copy-Item -LiteralPath $daemonPath -Destination "$vsCodeStage/bin/operon.exe"
Copy-Item -LiteralPath "$root/LICENSE" -Destination $vsCodeStage
$vsCodeManifest = Get-Content -LiteralPath "$root/apps/vscode/package.json" -Raw | ConvertFrom-Json
$vsCodeManifest.version = $version
$vsCodeManifest | Add-Member -NotePropertyName files -NotePropertyValue @('bin/**', 'media/**', 'out/**', 'ui/**') -Force
$vsCodeManifest | Add-Member -NotePropertyName repository -NotePropertyValue @{
    type = 'git'
    url = 'https://github.com/lukagray-dev/Operon.git'
} -Force
[System.IO.File]::WriteAllText("$vsCodeStage/package.json", ($vsCodeManifest | ConvertTo-Json -Depth 30))
# The repository README uses artwork that VSIX Markdown validation rejects.
$readme = @"
# Operon for VS Code

$($vsCodeManifest.description)

Open **Operon: Open Panel** from the Command Palette to get started.

[Operon documentation](https://github.com/lukagray-dev/Operon/tree/main/docs)
"@
[System.IO.File]::WriteAllText("$vsCodeStage/README.md", $readme)
$target = if ($Architecture -eq 'x86_64') { 'win32-x64' } else { 'win32-arm64' }
$arguments = @('package', '--target', $target, '--no-dependencies', '--out', "$output/operon-vscode-$Tag-$target.vsix")
if ($preRelease) { $arguments += '--pre-release' }
Push-Location -LiteralPath $vsCodeStage
try {
    npx.cmd --yes --package=@vscode/vsce@3.7.1 -- vsce @arguments
    if ($LASTEXITCODE -ne 0) { throw "VSIX packaging failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}
