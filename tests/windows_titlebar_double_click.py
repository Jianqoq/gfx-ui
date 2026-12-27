"""Exercise native caption double clicks against a freshly launched Windows executable.

Use a sample executable or supply a disposable application profile through its environment.
Only the child window is manipulated. The original cursor position is restored on exit.
"""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import subprocess
import time


user = c.WinDLL("user32", use_last_error=True)
user.SetThreadDpiAwarenessContext.argtypes = [w.HANDLE]
user.SetThreadDpiAwarenessContext.restype = w.HANDLE
user.SetThreadDpiAwarenessContext(c.c_void_p(-4))
user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
user.GetClientRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
user.ClientToScreen.argtypes = [w.HWND, c.POINTER(w.POINT)]
user.SetWindowPos.argtypes = [w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT]
user.ShowWindow.argtypes = [w.HWND, c.c_int]
user.IsZoomed.argtypes = [w.HWND]
user.IsWindowVisible.argtypes = [w.HWND]
user.GetForegroundWindow.restype = w.HWND
user.WindowFromPoint.argtypes = [w.POINT]
user.WindowFromPoint.restype = w.HWND
user.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
callback_type = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
user.EnumWindows.argtypes = [callback_type, w.LPARAM]


class Mouse(c.Structure):
    _fields_ = [("dx", w.LONG), ("dy", w.LONG), ("data", w.DWORD),
                ("flags", w.DWORD), ("time", w.DWORD), ("extra", c.c_size_t)]


class InputData(c.Union):
    _fields_ = [("mouse", Mouse)]


class Input(c.Structure):
    _fields_ = [("type", w.DWORD), ("data", InputData)]


user.SendInput.argtypes = [w.UINT, c.POINTER(Input), c.c_int]


def button(flags):
    event = Input(0, InputData(mouse=Mouse(0, 0, 0, flags, 0, 0)))
    if user.SendInput(1, c.byref(event), c.sizeof(event)) != 1:
        raise c.WinError(c.get_last_error())


def client(hwnd):
    rect, origin = w.RECT(), w.POINT()
    if not user.GetClientRect(hwnd, c.byref(rect)) or not user.ClientToScreen(hwnd, c.byref(origin)):
        raise c.WinError(c.get_last_error())
    return origin.x, origin.y, rect.right, rect.bottom


def find_window(pid):
    candidates = []

    @callback_type
    def visit(hwnd, _):
        owner = w.DWORD()
        user.GetWindowThreadProcessId(hwnd, c.byref(owner))
        if owner.value == pid and user.IsWindowVisible(hwnd):
            _, _, width, height = client(hwnd)
            candidates.append((width * height, hwnd))
        return True

    user.EnumWindows(visit, 0)
    return max(candidates)[1] if candidates else None


def double_click(position):
    user.SetCursorPos(*position)
    interval = user.GetDoubleClickTime() / 1000
    for index in range(2):
        button(0x0002)
        time.sleep(min(0.025, interval * 0.1))
        button(0x0004)
        if index == 0:
            time.sleep(min(0.08, interval * 0.2))


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    cursor = w.POINT()
    user.GetCursorPos(c.byref(cursor))
    results = []
    with (args.output / "application.log").open("w", encoding="utf-8") as log:
        child = subprocess.Popen([str(args.exe.resolve())], stdout=log, stderr=log)
        hwnd = None
        try:
            deadline = time.monotonic() + 20
            while time.monotonic() < deadline:
                hwnd = find_window(child.pid)
                if hwnd:
                    break
                if child.poll() is not None:
                    raise RuntimeError(f"Test executable exited {child.returncode}")
                time.sleep(0.05)
            if hwnd is None:
                raise RuntimeError("No visible child window")
            user.ShowWindow(hwnd, 9)
            user.SetWindowPos(hwnd, w.HWND(-1), 80, 80, 1200, 800, 0x0040)
            time.sleep(0.6)
            if user.GetForegroundWindow() != hwnd:
                x, y, _, height = client(hwnd)
                user.SetCursorPos(x + 24, y + height - 36)
                button(0x0002)
                time.sleep(0.025)
                button(0x0004)
                time.sleep(0.05)
            if user.GetForegroundWindow() != hwnd:
                raise RuntimeError("Test child is not foreground")
            for maximized in [False, True, False, True]:
                user.ShowWindow(hwnd, 3 if maximized else 9)
                time.sleep(user.GetDoubleClickTime() / 1000 + 0.1)
                if bool(user.IsZoomed(hwnd)) != maximized:
                    raise RuntimeError("Could not establish the initial window state")
                x, y, width, _ = client(hwnd)
                point = (x + int(width * 0.57), y + 18)
                foreground = user.GetForegroundWindow() == hwnd
                target_matches = user.WindowFromPoint(w.POINT(*point)) == hwnd
                double_click(point)
                deadline = time.monotonic() + 1.5
                while time.monotonic() < deadline and bool(user.IsZoomed(hwnd)) == maximized:
                    time.sleep(0.02)
                actual = bool(user.IsZoomed(hwnd))
                results.append({"case": "caption", "before_maximized": maximized,
                                "after_maximized": actual, "client": client(hwnd),
                                "foreground": foreground, "point_targets_child": target_matches,
                                "passed": actual != maximized and foreground and target_matches})
            user.ShowWindow(hwnd, 9)
            time.sleep(0.6)
            x, y, _, height = client(hwnd)
            double_click((x + 24, y + height - 36))
            time.sleep(0.25)
            results.append({"case": "client", "after_maximized": bool(user.IsZoomed(hwnd)),
                            "passed": not bool(user.IsZoomed(hwnd))})
            user.ShowWindow(hwnd, 3)
            time.sleep(user.GetDoubleClickTime() / 1000 + 0.1)
            x, y, width, _ = client(hwnd)
            start = (x + int(width * 0.57), y + 18)
            user.SetCursorPos(*start)
            button(0x0002)
            time.sleep(0.035)
            positions = []
            for step in range(1, 13):
                user.SetCursorPos(start[0] - step * 7, start[1] + step * 12)
                time.sleep(0.02)
                if not user.IsZoomed(hwnd):
                    positions.append(client(hwnd)[:2])
            button(0x0004)
            results.append({"case": "caption_drag", "positions": positions,
                            "passed": not bool(user.IsZoomed(hwnd)) and len(set(positions)) > 1})
            (args.output / "result.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
            print(json.dumps(results, indent=2), flush=True)
            return 0 if all(result["passed"] for result in results) else 1
        finally:
            button(0x0004)
            user.SetCursorPos(cursor.x, cursor.y)
            if hwnd and child.poll() is None:
                user.PostMessageW(hwnd, 0x0010, 0, 0)
                try:
                    child.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    child.terminate()
                    child.wait(timeout=4)


if __name__ == "__main__":
    raise SystemExit(run())
