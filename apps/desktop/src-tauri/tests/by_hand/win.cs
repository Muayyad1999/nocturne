using System;
using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;
public static class Win {
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] static extern void keybd_event(byte key, byte scan, uint f, UIntPtr e);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out Rect r);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr l);
  public static string Text(IntPtr h) { StringBuilder s = new StringBuilder(300); GetWindowTextW(h, s, 300); return s.ToString(); }
  public static string Class(IntPtr h) { StringBuilder s = new StringBuilder(300); GetClassNameW(h, s, 300); return s.ToString(); }
  public static string Place(IntPtr h) { Rect r; GetWindowRect(h, out r); return r.Left + "," + r.Top + " to " + r.Right + "," + r.Bottom; }
  public static IntPtr Find(uint pid, string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows(delegate(IntPtr h, IntPtr l) {
      uint of; GetWindowThreadProcessId(h, out of);
      if (of == pid && Text(h) == title) { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
  public static void Click(int x, int y) {
    SetCursorPos(x, y); Thread.Sleep(150);
    mouse_event(2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60); mouse_event(4, 0, 0, 0, UIntPtr.Zero);
  }
  public static void Escape() { keybd_event(0x1B, 0, 0, UIntPtr.Zero); keybd_event(0x1B, 0, 2, UIntPtr.Zero); }
}
public class Flashes : Form {
  [DllImport("user32.dll")] static extern bool RegisterShellHookWindow(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern uint RegisterWindowMessageW(string s);
  static uint hook;
  public static ConcurrentQueue<string> Seen = new ConcurrentQueue<string>();
  protected override bool ShowWithoutActivation { get { return true; } }
  protected override void OnHandleCreated(EventArgs e) { base.OnHandleCreated(e); hook = RegisterWindowMessageW("SHELLHOOK"); RegisterShellHookWindow(Handle); }
  protected override void WndProc(ref Message m) {
    if (hook != 0 && m.Msg == (int)hook && m.WParam.ToInt64() == 0x8006) Seen.Enqueue(Win.Text(m.LParam));
    base.WndProc(ref m);
  }
  public static void Start() {
    Thread t = new Thread(delegate() { Flashes f = new Flashes(); f.ShowInTaskbar = false; f.Opacity = 0; f.Size = new System.Drawing.Size(1, 1); Application.Run(f); });
    t.SetApartmentState(ApartmentState.STA); t.IsBackground = true; t.Start();
  }
  public static string Since() { string s; int n = 0; string last = ""; while (Seen.TryDequeue(out s)) { n++; last = s; } return n + (n > 0 ? " of '" + last + "'" : ""); }
}
