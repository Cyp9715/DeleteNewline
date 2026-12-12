[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$App,
    [Parameter(Mandatory)][string]$ExtractTo,
    [string]$PackageDir = (Join-Path $PSScriptRoot '..\dist')
)

$ErrorActionPreference = 'Stop'
$version = (Get-Item -LiteralPath "$App\DeleteNewline.exe").VersionInfo.ProductVersion
$base = "DeleteNewline-$version-x64"
$msi = Get-Item -LiteralPath "$PackageDir\$base.msi"
$msix = Get-Item -LiteralPath "$PackageDir\$base-Store-unsigned.msix"

# Require a fresh directory so a previous extraction cannot hide missing files.
$root = (New-Item -ItemType Directory -Path $ExtractTo).FullName
$msiDir = Join-Path $root 'msi'
$msixDir = Join-Path $root 'msix'
$log = Join-Path $root 'extract.log'

# Administrative extraction does not install the app or run the user skill action.
$arguments = @('/a', ('"{0}"' -f $msi.FullName), '/qn', ('TARGETDIR="{0}"' -f $msiDir), '/L*v', ('"{0}"' -f $log))
$result = Start-Process msiexec.exe -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
if ($result.ExitCode -ne 0) {
    if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Tail 30 | Out-Host }
    throw "MSI extraction failed ($($result.ExitCode))."
}
$hosts = @(Get-ChildItem -LiteralPath $msiDir -Recurse -File -Filter DeleteNewline.exe)
if ($hosts.Count -ne 1) { throw 'Expected exactly one host in the MSI.' }
$msiApp = $hosts[0].DirectoryName
[IO.Compression.ZipFile]::ExtractToDirectory($msix.FullName, $msixDir)

$payload = @(
    'DeleteNewline.exe', 'delete-newline-editor.exe', 'vcruntime140.dll',
    'Skill\SKILL.md', 'Skill\Invoke-DeleteNewline.ps1', 'LICENSE', 'ThirdPartyNotices.txt'
)
foreach ($file in $payload) {
    $expected = (Get-FileHash -LiteralPath (Join-Path $App $file)).Hash
    foreach ($dir in $msiApp, $msixDir) {
        $path = Join-Path $dir $file
        if ((Get-FileHash -LiteralPath $path).Hash -ne $expected) {
            throw "Packaged file differs from the staged build at $path"
        }
    }
}
$manifest = Get-FileHash -LiteralPath "$PSScriptRoot\..\Delete Newline\Package.appxmanifest"
if ((Get-FileHash -LiteralPath "$msixDir\AppxManifest.xml").Hash -ne $manifest.Hash) {
    throw 'Unexpected Store manifest in the MSIX.'
}

# The offline helper must also work when the UI and MCP server are closed.
$chain = @(@{ regex = '[\r\n]+'; replace = ' ' })
$outputText = & "$msiApp\Skill\Invoke-DeleteNewline.ps1" -Executable $hosts[0].FullName -Text ("한" + [Environment]::NewLine + "글") -Chain $chain
if ($outputText -cne '한 글') { throw 'The packaged skill failed the offline transformation.' }

Write-Host "Verified $base, $($payload.Count) shared files, the Store manifest and the offline skill."
[pscustomobject]@{ MsiHost = $hosts[0].FullName; MsixHost = "$msixDir\DeleteNewline.exe" }
