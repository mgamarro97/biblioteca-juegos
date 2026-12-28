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

gh release download "v$Vieja" -p '*-setup.exe' -O vieja-setup.exe
Start-Process .\vieja-setup.exe '/S' -Wait
Get-ChildItem "$env:LOCALAPPDATA\Media Tracker" | Out-String
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
Start-Process $exe; Start-Sleep 12; Estado '01-primera'
Tapar; Estado '02-tapada'
Start-Process $exe; Start-Sleep 4; Estado '03-reabierta-tapada'
[W]::ShowWindow((Ventana),6) | Out-Null; Start-Sleep 2; Estado '04-minimizada'
Start-Process $exe; Start-Sleep 4; Estado '05-reabierta-minimizada'
[W]::PostMessage((Ventana),0x10,0,0) | Out-Null; Start-Sleep 3; Estado '06-en-la-bandeja'
Start-Process $exe; Start-Sleep 4; Estado '07-reabierta-bandeja'
Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process
(Apps) | Stop-Process; Start-Sleep 3
1..4 | ForEach-Object { Start-Process $exe }; Start-Sleep 12; Estado '08-cuatro-a-la-vez'

# Actualización de verdad: el mismo comando que lanza el botón «Instalar y reiniciar».
Set-Content cdp.mjs @'
const t = (await (await fetch("http://127.0.0.1:9222/json")).json()).find(p => p.type === "page");
const ws = new WebSocket(t.webSocketDebuggerUrl);
ws.onopen = () => ws.send(JSON.stringify({id:1,method:"Runtime.evaluate",params:{awaitPromise:true,returnByValue:true,expression:"window.__TAURI_INTERNALS__.invoke('install_update').then(()=>'ok',e=>'ERROR '+JSON.stringify(e))"}}));
ws.onmessage = m => { console.log(m.data); process.exit(0) };
ws.onclose = () => { console.log("la app se ha cerrado"); process.exit(0) };
'@
$t0=Get-Date; $n = Start-Process node cdp.mjs -PassThru -NoNewWindow
$ant=''; $reintento=$false
while (((Get-Date)-$t0).TotalSeconds -lt 75) {
  $i=@(Get-Process | Where-Object Name -like 'media-tracker-*setup*')
  $f=[W]::GetForegroundWindow()
  $s="app=[$((Apps | ForEach-Object { "$($_.Id) v$($_.FileVersion)" }) -join ', ')] instalador=$($i.Count) delante='$([W]::T($f))'"
  if ($s -ne $ant) { "{0,6:n1}s {1}" -f ((Get-Date)-$t0).TotalSeconds,$s; $ant=$s; Foto ("act-{0:000.0}" -f ((Get-Date)-$t0).TotalSeconds) }
  Start-Sleep -Milliseconds 100
}
Estado '09-actualizada'
Start-Process $exe; Start-Sleep 4; Estado '10-reabierta-tras-actualizar'
