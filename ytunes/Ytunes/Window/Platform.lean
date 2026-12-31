import Ytunes.Window.Wayland

/-! The one place that names a windowing system. -/

def openWindow : (title : String) → IO Window := Wayland.openWindow
