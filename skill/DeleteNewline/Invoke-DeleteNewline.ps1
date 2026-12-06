[CmdletBinding(DefaultParameterSetName = 'Inline')]
param(
    [Parameter(Mandatory,ParameterSetName='Inline')]
    [Parameter(Mandatory,ParameterSetName='Name')]
    [Parameter(Mandatory,ParameterSetName='Index')]
    [AllowEmptyString()][string]$Text,
    [Parameter(Mandatory,ParameterSetName='Inline')][AllowEmptyCollection()][object[]]$Chain,
    [Parameter(Mandatory,ParameterSetName='List')][switch]$List,
    [Parameter(Mandatory,ParameterSetName='Name')][string]$ProfileName,
    [Parameter(Mandatory,ParameterSetName='Index')][ValidateRange(0,2147483647)][int]$ProfileIndex,
    [Parameter(ParameterSetName='Name')][Parameter(ParameterSetName='Index')][string]$GroupName,
    [string]$Executable
)

$ErrorActionPreference = 'Stop'
$packageData = $null
if (-not $Executable) {
    $Executable = Join-Path $env:LOCALAPPDATA 'Programs\CypSoft\DeleteNewline\DeleteNewline.exe'
    if (-not (Test-Path -LiteralPath $Executable -PathType Leaf)) {
        $package = Get-AppxPackage -Name '62164CypSoft.DeleteNewline' | Select-Object -First 1
        if ($package -and [version]$package.Version -ge [version]'4.0.0.0') {
            $Executable = Join-Path $package.InstallLocation 'DeleteNewline.exe'
            $packageData = Join-Path $env:LOCALAPPDATA "Packages\$($package.PackageFamilyName)\LocalState"
        }
    }
}
if (-not (Test-Path -LiteralPath $Executable -PathType Leaf)) {
    throw 'Install Delete Newline 4 or pass the absolute path to DeleteNewline.exe with -Executable.'
}
$utf8 = [Text.UTF8Encoding]::new($false)
$start = [Diagnostics.ProcessStartInfo]::new()
$start.FileName = (Resolve-Path -LiteralPath $Executable).Path
$start.Arguments = if ($List) { '--profiles' } else { '--transform' }
if ($packageData) { $start.Arguments = '--data-dir "' + $packageData + '" ' + $start.Arguments }
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardInput = $true
$start.RedirectStandardOutput = $true
$start.StandardOutputEncoding = $utf8
$request = @{ input = $Text }
switch ($PSCmdlet.ParameterSetName) {
    'Inline' { $request.chain = @($Chain) }
    'Name' { $request.profileName = $ProfileName }
    'Index' { $request.profileIndex = $ProfileIndex }
}
if ($GroupName) { $request.groupName = $GroupName }
$body = $utf8.GetBytes(($request | ConvertTo-Json -Depth 8 -Compress))
$process = [Diagnostics.Process]::Start($start)
try {
    $result = $process.StandardOutput.ReadToEndAsync()
    if (-not $List) { $process.StandardInput.BaseStream.Write($body, 0, $body.Length) }
    $process.StandardInput.Close()
    if (-not $process.WaitForExit(15000)) {
        $process.Kill()
        throw 'Delete Newline did not finish in 15 seconds.'
    }
    # Preserve ISO timestamps exactly. PowerShell's default JSON parser
    # can silently convert text into a localized DateTime string.
    $json = $result.GetAwaiter().GetResult()
    if ($PSVersionTable.PSVersion -ge [version]'7.5') {
        $reply = $json | ConvertFrom-Json -DateKind String
    } elseif ($PSVersionTable.PSEdition -eq 'Desktop') {
        Add-Type -AssemblyName System.Web.Extensions
        $parser = [System.Web.Script.Serialization.JavaScriptSerializer]::new()
        $parser.MaxJsonLength = [int]::MaxValue
        $reply = $parser.DeserializeObject($json)
    } else {
        $reader = [Newtonsoft.Json.JsonTextReader]::new([IO.StringReader]::new($json))
        $reader.DateParseHandling = [Newtonsoft.Json.DateParseHandling]::None
        try { $reply = [Newtonsoft.Json.Linq.JObject]::Load($reader) } finally { $reader.Close() }
    }
    if ($List -and $process.ExitCode -eq 0) { return $reply }
    if ($process.ExitCode -ne 0 -or $null -eq $reply.output) {
        if ($reply.error) { throw $reply.error }
        throw 'No transformation result. Check the Delete Newline version.'
    }
    return [string]$reply.output
}
finally { $process.Dispose() }
