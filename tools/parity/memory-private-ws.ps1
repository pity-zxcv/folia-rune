param([Parameter(Mandatory=$true)][int]$RootPid)
$all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
$children = @{}
foreach ($p in $all) {
  $parent = [int]$p.ParentProcessId
  if (-not $children.ContainsKey($parent)) { $children[$parent] = @() }
  $children[$parent] += [int]$p.ProcessId
}
$wanted = @{}
$queue = New-Object System.Collections.Queue
$queue.Enqueue($RootPid)
while ($queue.Count -gt 0) {
  $currentPid = [int]$queue.Dequeue()
  if ($wanted.ContainsKey($pid)) { continue }
  $wanted[$currentPid] = $true
  if ($children.ContainsKey($currentPid)) { foreach ($child in $children[$currentPid]) { $queue.Enqueue($child) } }
}
$rows = @{}
foreach ($proc in (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process)) {
  $rows[[string]$proc.IDProcess] = [double]$proc.WorkingSetPrivate
}
$sum = 0.0
$seen = New-Object System.Collections.Generic.List[int]
foreach ($key in $rows.Keys) {
  $id = [int]$key
  if ($wanted.ContainsKey($id)) {
    $sum += $rows[$key]
    $seen.Add($id)
  }
}
[pscustomobject]@{
  rootPid = $RootPid
  processIds = @($seen.ToArray() | Sort-Object)
  processCount = $seen.Count
  bytes = [int64]$sum
  megabytes = [math]::Round($sum / 1MB, 2)
} | ConvertTo-Json -Compress
