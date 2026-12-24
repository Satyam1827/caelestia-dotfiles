import Shell from "gi://Shell";
const toEntry = (info) => ({
  id: info.get_id() ?? "",
  name: info.get_name(),
  genericName: info.get_generic_name() ?? undefined,
  description: info.get_description() ?? undefined,
  executable: info.get_executable() || undefined,
  keywords: info.get_keywords() ?? [],
  icon: info.get_icon() ? { gicon: info.get_icon() } : { name: "application-x-executable" },
});

export class ShellAppCatalog {
  appSystem = Shell.AppSystem.get_default();
  usage = Shell.AppUsage.get_default();
  cache = null;
  installedChangedId;
  constructor() {
    this.installedChangedId = this.appSystem.connect(
      "installed-changed",
      () => (this.cache = null),
    );
  }
  list() {
    const usage = this.buildUsageMap();
    return this.readInstalled().map((app) => ({ ...app, usage: usage.get(app.id) ?? 0 }));
  }
  launch(id) {
    this.appSystem.lookup_app(id)?.activate();
  }
  launchNewWindow(id) {
    this.appSystem.lookup_app(id)?.open_new_window(-1);
  }
  destroy() {
    this.appSystem.disconnect(this.installedChangedId);
  }
  readInstalled() {
    this.cache ??= this.appSystem
      .get_installed()
      .filter((info) => info.should_show())
      .map((info) => toEntry(info))
      .filter((app) => app.id);
    return this.cache;
  }
  buildUsageMap() {
    const mostUsed = this.usage.get_most_used();
    return new Map(mostUsed.map((app, index) => [app.get_id(), 1 - index / mostUsed.length]));
  }
}
