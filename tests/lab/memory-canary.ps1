# Recherche d'un secret « canari » dans la mémoire de Younji après verrouillage (plan de tests
# adversariaux, lot 3). Windows, dans la VM `younji-win`. Voir ENVIRONNEMENT_DE_TEST.md §8.
#
# Les canaris sont des valeurs uniques choisies pour ce test (jamais un vrai mot de passe),
# saisis de façon masquée : ils ne passent ni en argument ni dans l'historique.
# Le script vide la mémoire (procdump -ma, Sysinternals) de younji.exe et de ses processus
# WebView2, compte chaque canari en UTF-8 et en UTF-16LE, puis supprime les vidages.
#
# Usage, dans un PowerShell administrateur :  .\memory-canary.ps1 -ProcDump C:\outils\procdump64.exe
param([Parameter(Mandatory = $true)][string]$ProcDump)
$ErrorActionPreference = 'Stop'

$app = @(Get-Process -Name younji -ErrorAction SilentlyContinue)
if ($app.Count -eq 0) { Write-Error "Younji n'est pas lancé." }
$ids = @($app.Id)
# Processus WebView2 enfants (et petits-enfants) de Younji.
$all = Get-CimInstance Win32_Process
do {
  $added = @($all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId })
  $ids += $added.ProcessId
} while ($added.Count -gt 0)

$canaries = @()
while ($true) {
  $secure = Read-Host 'Canari (vide pour finir)' -AsSecureString
  $plain = [Net.NetworkCredential]::new('', $secure).Password
  if ([string]::IsNullOrEmpty($plain)) { break }
  $canaries += $plain
}
if ($canaries.Count -eq 0) { Write-Error 'Aucun canari.' }

function Count-Bytes([string]$path, [byte[]]$needle) {
  # Lecture par blocs avec chevauchement : les vidages de WebView2 sont gros.
  $count = 0; $block = 64MB; $overlap = $needle.Length - 1
  $stream = [IO.File]::OpenRead($path)
  try {
    $buffer = New-Object byte[] ($block + $overlap); $carry = 0
    while (($read = $stream.Read($buffer, $carry, $block)) -gt 0) {
      $len = $carry + $read
      for ($i = [Array]::IndexOf($buffer, $needle[0], 0, $len); $i -ge 0 -and $i -le $len - $needle.Length; $i = [Array]::IndexOf($buffer, $needle[0], $i + 1, $len - $i - 1)) {
        $match = $true
        for ($j = 1; $j -lt $needle.Length; $j++) { if ($buffer[$i + $j] -ne $needle[$j]) { $match = $false; break } }
        if ($match) { $count++ }
        if ($i + 1 -ge $len) { break }
      }
      $carry = [Math]::Min($overlap, $len)
      [Array]::Copy($buffer, $len - $carry, $buffer, 0, $carry)
    }
  } finally { $stream.Dispose() }
  return $count
}

$work = Join-Path $env:TEMP ("younji-canary-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $work | Out-Null
$found = 0
try {
  foreach ($id in $ids) {
    $name = (Get-Process -Id $id -ErrorAction SilentlyContinue).ProcessName
    $dump = Join-Path $work "$id.dmp"
    & $ProcDump -accepteula -ma $id $dump | Out-Null
    if (-not (Test-Path $dump)) { Write-Warning "pid $id ($name) : vidage impossible"; continue }
    for ($k = 0; $k -lt $canaries.Count; $k++) {
      $n8 = Count-Bytes $dump ([Text.Encoding]::UTF8.GetBytes($canaries[$k]))
      $n16 = Count-Bytes $dump ([Text.Encoding]::Unicode.GetBytes($canaries[$k]))
      # Seul le numéro du canari est affiché, jamais sa valeur.
      Write-Output "pid $id ($name) : canari n°$($k + 1) : UTF-8 $n8, UTF-16 $n16"
      $found += $n8 + $n16
    }
    Remove-Item $dump -Force
  }
} finally {
  Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
  $canaries = $null
}
if ($found -gt 0) { Write-Output 'TROUVÉ : au moins un canari est encore en mémoire après verrouillage.'; exit 1 }
Write-Output 'OK : aucun canari trouvé.'
