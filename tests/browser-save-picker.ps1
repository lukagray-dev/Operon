$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class OperonSmokeChoose {
 delegate bool EnumProc(IntPtr h, IntPtr arg);
 [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, EnumProc f, IntPtr arg);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int max);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr h);
 [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
 [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, string value, uint flags, uint timeout, out IntPtr result);
 static string Class(IntPtr h) { var s = new StringBuilder(256); GetClassName(h, s, 256); return s.ToString(); }
 public static string Editors(IntPtr h) {
   var result = new List<string>();
   EnumChildWindows(h, (child, unused) => {
     var cls = Class(child);
     if (cls.Contains("Edit") || cls.Contains("Combo")) result.Add(cls + " id=" + GetDlgCtrlID(child) + " visible=" + IsWindowVisible(child));
     return true;
   }, IntPtr.Zero);
   return String.Join(", ", result.ToArray());
 }
 public static IntPtr PickEdit(IntPtr h) {
   IntPtr matched = IntPtr.Zero;
   EnumChildWindows(h, (child, unused) => {
     if (Class(child) != "Edit" || !IsWindowVisible(child)) return true;
     var parent = Class(GetParent(child));
     if (parent.StartsWith("ComboBox") || GetDlgCtrlID(child) == 1152) { matched = child; return false; }
     return true;
   }, IntPtr.Zero);
   return matched;
 }
}
"@
$root = [System.Windows.Automation.AutomationElement]::RootElement
$title = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty, 'Select download folder for browser-check.txt')
for ($attempt = 0; $attempt -lt 70; $attempt++) {
  $dialog = $root.FindFirst([System.Windows.Automation.TreeScope]::Children, $title)
  if ($dialog -and $dialog.Current.ProcessId -eq [int]$env:OPERON_BROWSER_SMOKE_PID) {
    $window = [IntPtr]$dialog.Current.NativeWindowHandle
    $field = [OperonSmokeChoose]::PickEdit($window)
    if ($attempt -eq 20) { Write-Output ([OperonSmokeChoose]::Editors($window)) }
    if ($field -ne [IntPtr]::Zero) {
      $outcome = [IntPtr]::Zero
      $sent = [OperonSmokeChoose]::SendMessageTimeout($field, 0xc, [IntPtr]0, $env:OPERON_BROWSER_TEST_DOWNLOAD_DIR, 2, 1000, [ref]$outcome)
      if ($sent -eq [IntPtr]::Zero -or $outcome -eq [IntPtr]::Zero) { throw 'folder field did not accept the temporary path' }
      $button = [OperonSmokeChoose]::GetDlgItem($window, 1)
      if ([OperonSmokeChoose]::PostMessage($window, 0x111, [IntPtr]1, $button)) {
        Start-Sleep -Milliseconds 650
        $sameDialog = $root.FindFirst([System.Windows.Automation.TreeScope]::Children, $title)
        if ($sameDialog -and $sameDialog.Current.NativeWindowHandle -eq $window.ToInt32() -and $sameDialog.Current.ProcessId -eq [int]$env:OPERON_BROWSER_SMOKE_PID) {
          [OperonSmokeChoose]::PostMessage($window, 0x111, [IntPtr]1, $button) | Out-Null
        }
        Write-Output 'selected temporary download folder'
        exit 0
      }
    }
  }
  Start-Sleep -Milliseconds 100
}
throw 'could not find the native folder entry field'
