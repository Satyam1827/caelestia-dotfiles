import Meta from "gi://Meta";
import Shell from "gi://Shell";
import * as Main from "resource:///org/gnome/shell/ui/main.js";
const SEARCHABLE_TYPES = new Set([Meta.WindowType.NORMAL, Meta.WindowType.DIALOG]);
const isSearchable = (window) =>
  !window.is_skip_taskbar() && SEARCHABLE_TYPES.has(window.get_window_type());

export class ShellWindowCatalog {
  tracker = Shell.WindowTracker.get_default();
  list() {
    return this.listWindows().map((window) => this.toEntry(window));
  }
  focus(id) {
    const window = this.listWindows().find((candidate) => String(candidate.get_id()) === id);
    if (window) Main.activateWindow(window);
  }
  listWindows() {
    return global.display.get_tab_list(Meta.TabList.NORMAL_ALL, null).filter(isSearchable);
  }
  toEntry(window) {
    const app = this.tracker.get_window_app(window);
    const appName = app?.get_name() ?? "";
    const gicon = app?.get_icon();
    return {
      id: String(window.get_id()),
      title: window.get_title() ?? appName,
      appName,
      icon: gicon ? { gicon } : { name: "focus-windows-symbolic" },
    };
  }
}
