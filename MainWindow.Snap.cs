using System.Runtime.InteropServices;
using System.Windows.Automation;

namespace LocalDeck;

public partial class MainWindow
{
    private SnapDivider[] _dividerRects = Array.Empty<SnapDivider>();
    private int _dividerScanRunning;
    private long _lastDividerScan;
    // WM_MOVING uses screen pixels, including on mixed-DPI desktops.
    private IntPtr WindowSnapHook(IntPtr hwnd, int message, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (message != 0x0216 || !_settings.WindowSnapEnabled || lParam == IntPtr.Zero) return IntPtr.Zero;

        var moving = Marshal.PtrToStructure<SnapRect>(lParam);
        var threshold = Math.Max(1, (int)Math.Round(12 * GetDpiForWindow(hwnd) / 96.0));
        int? bestX = null, bestY = null;
        void ConsiderX(int delta) { if (Math.Abs(delta) <= threshold && (bestX is null || Math.Abs(delta) < Math.Abs(bestX.Value))) bestX = delta; }
        void ConsiderY(int delta) { if (Math.Abs(delta) <= threshold && (bestY is null || Math.Abs(delta) < Math.Abs(bestY.Value))) bestY = delta; }

        var monitor = MonitorFromRect(ref moving, 2);
        var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
        if (GetMonitorInfo(monitor, ref info))
        {
            ConsiderX(info.Work.Left - moving.Left); ConsiderX(info.Work.Right - moving.Right);
            ConsiderY(info.Work.Top - moving.Top); ConsiderY(info.Work.Bottom - moving.Bottom);
        }

        var nearbyWindows = new List<IntPtr>();
        EnumWindows((other, _) =>
        {
            if (other == hwnd || !IsWindowVisible(other) || IsIconic(other)) return true;
            if (DwmGetWindowAttribute(other, 14, out int cloaked, sizeof(int)) == 0 && cloaked != 0) return true;
            if (DwmGetWindowAttribute(other, 9, out SnapRect target, Marshal.SizeOf<SnapRect>()) != 0 && !GetWindowRect(other, out target)) return true;
            if (target.Right <= target.Left || target.Bottom <= target.Top) return true;
            if (moving.Right > target.Left && moving.Left < target.Right && moving.Bottom > target.Top && moving.Top < target.Bottom)
                nearbyWindows.Add(other);
            if (moving.Bottom > target.Top && moving.Top < target.Bottom)
            {
                ConsiderX(target.Left - moving.Right); ConsiderX(target.Right - moving.Left);
                ConsiderX(target.Left - moving.Left); ConsiderX(target.Right - moving.Right);
            }
            if (moving.Right > target.Left && moving.Left < target.Right)
            {
                ConsiderY(target.Top - moving.Bottom); ConsiderY(target.Bottom - moving.Top);
                ConsiderY(target.Top - moving.Top); ConsiderY(target.Bottom - moving.Bottom);
            }
            return true;
        }, IntPtr.Zero);

        if (Environment.TickCount64 - _lastDividerScan > 750 && Interlocked.CompareExchange(ref _dividerScanRunning, 1, 0) == 0)
        {
            _lastDividerScan = Environment.TickCount64;
            var windows = nearbyWindows.Take(4).ToArray();
            _ = Task.Run(() => ScanDividers(windows));
        }
        foreach (var candidate in Volatile.Read(ref _dividerRects))
        {
            if (!nearbyWindows.Contains(candidate.Window)) continue;
            var divider = candidate.Rect;
            var width = divider.Right - divider.Left;
            var height = divider.Bottom - divider.Top;
            if (height >= 40 && width <= 16 && moving.Bottom > divider.Top && moving.Top < divider.Bottom)
            {
                var x = (divider.Left + divider.Right) / 2;
                ConsiderX(x - moving.Left); ConsiderX(x - moving.Right);
            }
            if (width >= 40 && height <= 16 && moving.Right > divider.Left && moving.Left < divider.Right)
            {
                var y = (divider.Top + divider.Bottom) / 2;
                ConsiderY(y - moving.Top); ConsiderY(y - moving.Bottom);
            }
        }

        moving.Left += bestX ?? 0; moving.Right += bestX ?? 0;
        moving.Top += bestY ?? 0; moving.Bottom += bestY ?? 0;
        Marshal.StructureToPtr(moving, lParam, false);
        handled = true;
        return new IntPtr(1);
    }

    private void ScanDividers(IntPtr[] windows)
    {
        var found = new List<SnapDivider>();
        try
        {
            var condition = new OrCondition(
                new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Separator),
                new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Thumb));
            foreach (var window in windows)
            {
                try
                {
                    var root = AutomationElement.FromHandle(window);
                    if (root is null) continue;
                    var elements = root.FindAll(TreeScope.Descendants, condition);
                    foreach (AutomationElement element in elements)
                    {
                        if (element.Current.IsOffscreen) continue;
                        var parent = TreeWalker.ControlViewWalker.GetParent(element);
                        if (parent?.Current.ControlType == ControlType.ScrollBar) continue;
                        var rect = element.Current.BoundingRectangle;
                        if (rect.IsEmpty || rect.Width <= 0 || rect.Height <= 0) continue;
                        found.Add(new SnapDivider(window, new SnapRect { Left = (int)rect.Left, Top = (int)rect.Top, Right = (int)rect.Right, Bottom = (int)rect.Bottom }));
                    }
                }
                catch (ElementNotAvailableException) { }
                catch (System.Runtime.InteropServices.COMException) { }
                catch (InvalidOperationException) { }
                catch (System.UnauthorizedAccessException) { }
            }
            Volatile.Write(ref _dividerRects, found.ToArray());
        }
        finally { Interlocked.Exchange(ref _dividerScanRunning, 0); }
    }

    private readonly record struct SnapDivider(IntPtr Window, SnapRect Rect);
    [StructLayout(LayoutKind.Sequential)] private struct SnapRect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Auto)] private struct MonitorInfo { public int Size; public SnapRect Monitor, Work; public int Flags; }
    private delegate bool EnumWindowsCallback(IntPtr hwnd, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsCallback callback, IntPtr data);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern bool IsIconic(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr hwnd, out SnapRect rect);
    [DllImport("user32.dll")] private static extern IntPtr MonitorFromRect(ref SnapRect rect, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Auto)] private static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfo info);
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("dwmapi.dll")] private static extern int DwmGetWindowAttribute(IntPtr hwnd, int attribute, out SnapRect value, int size);
    [DllImport("dwmapi.dll")] private static extern int DwmGetWindowAttribute(IntPtr hwnd, int attribute, out int value, int size);
}
