param([string]$Vieja)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class W {
  delegate bool E(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(E e, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  public static string T(IntPtr h){ var s=new StringBuilder(300); GetWindowText(h,s,300); return s.ToString(); }
  public static uint P(IntPtr h){ uint p; GetWindowThreadProcessId(h,out p); return p; }
  public static IntPtr Find(uint pid, string t){ IntPtr r=IntPtr.Zero; EnumWindows((h,l)=>{ if(P(h)==pid && T(h)==t){r=h;return false;} return true;}, IntPtr.Zero); return r; }
}
'@
New-Item -ItemType Directory -Force capturas | Out-Null
$exe = "$env:LOCALAPPDATA\Media Tracker\biblioteca-juegos.exe"
function Foto($n) { try { $b=[Windows.Forms.Screen]::PrimaryScreen.Bounds; $i=New-Object Drawing.Bitmap $b.Width,$b.Height; [Drawing.Graphics]::FromImage($i).CopyFromScreen(0,0,0,0,$i.Size); $i.Save("$PWD\capturas\$n.png") } catch { "sin captura: $_" } }
function Apps { @(Get-Process biblioteca-juegos -ErrorAction SilentlyContinue) }
function Estado($n) {
  $f=[W]::GetForegroundWindow(); $a=Apps
  $v = $a | ForEach-Object { $h=[W]::Find($_.Id,'Media Tracker'); "pid $($_.Id) v$($_.FileVersion) visible=$([W]::IsWindowVisible($h)) minimizada=$([W]::IsIconic($h)) delante=$($f -eq $h -and $h -ne 0)" }
  "[$n] apps=$($a.Count) | $($v -join ' ; ') | delante: '$([W]::T($f))' pid $([W]::P($f))"
  Foto $n
}
function Ventana { $a=(Apps)[0]; [W]::Find($a.Id,'Media Tracker') }
function Tapar { Start-Process notepad; Start-Sleep 3 }


# Espera al instalador que compila el otro flujo para este mismo commit.
$run=$null
foreach ($k in 1..120) {
  $run=gh api "repos/$env:GITHUB_REPOSITORY/actions/runs?head_sha=$env:GITHUB_SHA" --jq '.workflow_runs[]|select(.path|endswith("windows.yml"))|"\(.id) \(.status) \(.conclusion)"'
  if ($run -match 'completed') { break }; Start-Sleep 15
}
"compilacion: $run"
if ($run -notmatch 'success') { throw 'La compilacion ha fallado' }
gh run download ($run -split ' ')[0] -n instalador-windows -D nuevo
$nuevo=(Get-ChildItem nuevo -Recurse -Filter '*-setup.exe')[0]
$vNueva=[regex]::Match($nuevo.Name,'\d+\.\d+\.\d+').Value
gh release download "v$Vieja" -p '*-setup.exe' -O vieja-setup.exe
gh release download v0.3.341 -p '*-setup.exe' -O "$env:TEMP\media-tracker-0.3.341-1-setup.exe"
Copy-Item $nuevo.FullName "$env:TEMP\media-tracker-$vNueva-1-setup.exe"
function Actualiza($v, $extra) {
  (Apps) | Stop-Process; Start-Sleep 2
  Start-Process .\vieja-setup.exe '/S' -Wait
  Start-Process $exe; Start-Sleep 8; Tapar; Estado "$v-antes"
  $t0=Get-Date; $ant=''; $abierta=$false
  Start-Process "$env:TEMP\media-tracker-$v-1-setup.exe" '/P','/UPDATE','/ABRIR'
  (Apps) | Stop-Process
  while (((Get-Date)-$t0).TotalSeconds -lt 15) {
    $i=@(Get-Process | Where-Object Name -like 'media-tracker-*setup*')
    $a=Apps; $vis=@($a | Where-Object { $h=[W]::Find($_.Id,'Media Tracker'); $h -ne 0 -and [W]::IsWindowVisible($h) }).Count
    if ($extra -and -not $abierta -and $a.Count) { Start-Process $exe; $abierta=$true }
    $s="procesos=$($a.Count) ventanas=$vis instalador=$($i.Count) delante='$([W]::T([W]::GetForegroundWindow()))'"
    if ($s -ne $ant) { "{0,6:n1}s {1}" -f ((Get-Date)-$t0).TotalSeconds,$s; $ant=$s }
    Start-Sleep -Milliseconds 50
  }
  Estado "$v-despues"
}
"--- Como estaba"; Actualiza '0.3.341' $false
"--- Con el arreglo"; Actualiza $vNueva $false
"--- Con el arreglo y abriendola a la vez"; Actualiza $vNueva $true
Start-Process $exe; Start-Sleep 3; Estado 'reabierta'
