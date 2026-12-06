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
}
finally { $out.Dispose() }
