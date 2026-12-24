import Gio from "gi://Gio";

export class ShellLauncher {
  openUri(uri) {
    Gio.AppInfo.launch_default_for_uri(uri, global.create_app_launch_context(0, -1));
  }
  openPath(path) {
    this.openUri(Gio.File.new_for_path(path).get_uri());
  }
}
