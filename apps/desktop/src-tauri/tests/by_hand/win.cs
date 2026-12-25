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
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);
  // Windows' own popups are not among the windows a program may list, only
  // among those it may ask for by their class.
  public static IntPtr Core(string title) {
    IntPtr h = IntPtr.Zero;
    while ((h = FindWindowExW(IntPtr.Zero, h, "Windows.UI.Core.CoreWindow", null)) != IntPtr.Zero) if (Text(h) == title) return h;
    return IntPtr.Zero;
  }
  public static string Cores() {
    StringBuilder all = new StringBuilder(); IntPtr h = IntPtr.Zero;
    while ((h = FindWindowExW(IntPtr.Zero, h, "Windows.UI.Core.CoreWindow", null)) != IntPtr.Zero) all.Append("'" + Text(h) + "' at " + Place(h) + (IsWindowVisible(h) ? "" : ", not visible") + "; ");
    return all.ToString();
  }
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Mode {
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Device;
    public ushort Version, Driver, Size, Extra; public uint Fields;
    public int X, Y; public uint Orientation, FixedOutput;
    public short Color, Duplex, YResolution, TrueType, Collate;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Form;
    public ushort LogPixels; public uint Bits, Width, Height, Flags, Frequency, IcmMethod, IcmIntent, Media, Dither, Reserved1, Reserved2, PanningWidth, PanningHeight;
  }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettingsW(string device, int mode, ref Mode m);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettingsW(ref Mode m, uint flags);
  public static string Resize(uint w, uint h) {
    Mode m = new Mode(); m.Size = (ushort)Marshal.SizeOf(typeof(Mode));
    StringBuilder all = new StringBuilder();
    for (int i = 0; EnumDisplaySettingsW(null, i, ref m); i++) all.Append(m.Width + "x" + m.Height + " ");
    if (!EnumDisplaySettingsW(null, -1, ref m)) return "the screen's mode could not be read; modes " + all;
    string was = m.Width + "x" + m.Height;
    m.Width = w; m.Height = h; m.Fields = 0x80000 | 0x100000;
    return "was " + was + ", asked for " + w + "x" + h + ": " + ChangeDisplaySettingsW(ref m, 0) + "; modes " + all;
  }
  public static void ClickRight(int x, int y) {
    SetCursorPos(x, y); Thread.Sleep(150);
    mouse_event(8, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60); mouse_event(16, 0, 0, 0, UIntPtr.Zero);
  }
  public static void Away(int x, int y) { SetCursorPos(x, y); }
  public static void Nudge() { mouse_event(1, 3, 0, 0, UIntPtr.Zero); mouse_event(1, -3, 0, 0, UIntPtr.Zero); }
  [StructLayout(LayoutKind.Sequential)] struct Last { public uint Size, Time; }
  [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref Last l);
  public static uint Idle() { Last l = new Last(); l.Size = 8; GetLastInputInfo(ref l); return unchecked((uint)Environment.TickCount - l.Time); }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, string l, uint f, uint ms, out IntPtr r);
  public static string Told(string what) { IntPtr r; return SendMessageTimeoutW(new IntPtr(0xffff), 0x1A, IntPtr.Zero, what, 2, 3000, out r).ToString(); }
  public static void Click(int x, int y) {
    SetCursorPos(x, y); Thread.Sleep(150);
    mouse_event(2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60); mouse_event(4, 0, 0, 0, UIntPtr.Zero);
  }
  [StructLayout(LayoutKind.Sequential)] struct Spot { public int X, Y; }
  [DllImport("user32.dll")] static extern bool GetCursorPos(out Spot p);
  public static string Pointer() { Spot p; GetCursorPos(out p); return p.X + "," + p.Y; }
  // The way a hand moves it: many small movements, and Windows hears of each.
  public static void Glide(int x, int y) {
    for (int i = 0; i < 600; i++) {
      Spot p; GetCursorPos(out p);
      int dx = x - p.X, dy = y - p.Y, far = Math.Max(Math.Abs(dx), Math.Abs(dy));
      if (far <= 2) return;
      int step = Math.Min(far, 12);
      mouse_event(1, dx * step / far, dy * step / far, 0, UIntPtr.Zero); Thread.Sleep(6);
    }
  }
  public static void Press() { mouse_event(2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60); mouse_event(4, 0, 0, 0, UIntPtr.Zero); }
  public static void Keys(byte[] keys) {
    for (int i = 0; i < keys.Length; i++) { keybd_event(keys[i], 0, 0, UIntPtr.Zero); Thread.Sleep(40); }
    for (int i = keys.Length - 1; i >= 0; i--) { keybd_event(keys[i], 0, 2, UIntPtr.Zero); Thread.Sleep(40); }
  }
}
// The Start menu entry the installer makes, which is what lets Windows know
// the application by its name: a shortcut that carries its identifier.
public static class Shortcut {
  [ComImport, Guid("00021401-0000-0000-C000-000000000046")] class ShellLink { }
  [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("000214F9-0000-0000-C000-000000000046")]
  interface IShellLinkW {
    void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder file, int max, IntPtr data, uint flags);
    void GetIDList(out IntPtr list);
    void SetIDList(IntPtr list);
    void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder name, int max);
    void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string name);
    void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder dir, int max);
    void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string dir);
    void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder args, int max);
    void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string args);
    void GetHotkey(out ushort key);
    void SetHotkey(ushort key);
    void GetShowCmd(out int show);
    void SetShowCmd(int show);
    void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path, int max, out int index);
    void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string path, int index);
    void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path, uint reserved);
    void Resolve(IntPtr window, uint flags);
    void SetPath([MarshalAs(UnmanagedType.LPWStr)] string file);
  }
  [StructLayout(LayoutKind.Sequential, Pack = 4)] struct PropertyKey { public Guid Format; public int Id; }
  [StructLayout(LayoutKind.Explicit, Size = 24)] struct PropVariant { [FieldOffset(0)] public ushort Type; [FieldOffset(8)] public IntPtr Pointer; }
  [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")]
  interface IPropertyStore {
    void GetCount(out uint count);
    void GetAt(uint index, out PropertyKey key);
    void GetValue(ref PropertyKey key, out PropVariant value);
    void SetValue(ref PropertyKey key, ref PropVariant value);
    void Commit();
  }
  public static void Make(string path, string target, string id) {
    IShellLinkW link = (IShellLinkW)new ShellLink();
    link.SetPath(target);
    link.SetWorkingDirectory(System.IO.Path.GetDirectoryName(target));
    IPropertyStore store = (IPropertyStore)link;
    PropertyKey key = new PropertyKey(); key.Format = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"); key.Id = 5;
    PropVariant value = new PropVariant(); value.Type = 31; value.Pointer = Marshal.StringToCoTaskMemUni(id);
    store.SetValue(ref key, ref value);
    store.Commit();
    Marshal.FreeCoTaskMem(value.Pointer);
    ((System.Runtime.InteropServices.ComTypes.IPersistFile)link).Save(path, true);
  }
}
public class Flashes : Form {
  [DllImport("user32.dll")] static extern bool RegisterShellHookWindow(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern uint RegisterWindowMessageW(string s);
  static uint hook;
  public static ConcurrentQueue<string> Seen = new ConcurrentQueue<string>();
  protected override bool ShowWithoutActivation { get { return true; } }
  // Never the window Windows turns to when another one is minimised.
  protected override CreateParams CreateParams { get { CreateParams with = base.CreateParams; with.ExStyle |= 0x08000080; return with; } }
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
