param([Parameter(Mandatory)][string]$App)
$ErrorActionPreference = 'Stop'
$utf8 = [Text.UTF8Encoding]::new($false)
$out = [IO.StreamWriter]::new((Join-Path $App 'ThirdPartyNotices.txt'),$false,$utf8)
try {
    $meta = cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot enumerate dependencies' }
    $out.WriteLine('Delete Newline — third-party components')
    foreach($crate in $meta.packages | Sort-Object name,version) {
        if (!$crate.source) { continue }
        $out.WriteLine("`r`n----- $($crate.name) $($crate.version) · $($crate.license) -----")
        if ($crate.repository) { $out.WriteLine($crate.repository) }
        $path = Split-Path $crate.manifest_path
        foreach ($f in Get-ChildItem -LiteralPath $path -File | Where-Object { $_.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE)([._-].*)?$' }) {
            $out.WriteLine([IO.File]::ReadAllText($f.FullName))
        }
    }
    $nuget = if($env:NUGET_PACKAGES){$env:NUGET_PACKAGES}else{ Join-Path $env:USERPROFILE '.nuget\packages' }
    $deps = Get-Content (Join-Path $App 'DeleteNewline.deps.json') -Raw | ConvertFrom-Json
    foreach($lib in $deps.libraries.PSObject.Properties.Name) {
        $relative = ($lib -replace '^runtimepack\.','').ToLowerInvariant()
        $path = Join-Path $nuget $relative
        if (!(Test-Path -LiteralPath $path)) { continue }
        $out.WriteLine("----- $lib -----")
        foreach ($f in Get-ChildItem -LiteralPath $path -File | Where-Object { $_.Name -match '^(LICENSE|THIRD.*NOTICES)' }) {
            $out.WriteLine([IO.File]::ReadAllText($f.FullName))
        }
    }
}
finally { $out.Dispose() }
