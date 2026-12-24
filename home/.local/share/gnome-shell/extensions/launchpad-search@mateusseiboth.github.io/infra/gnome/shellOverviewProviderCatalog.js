import Gio from "gi://Gio";
import St from "gi://St";
import * as Main from "resource:///org/gnome/shell/ui/main.js";
const ICON_SIZE = 32;
const RESULTS_PER_PROVIDER = 3;
const FALLBACK_ICON = { name: "system-search-symbolic" };
const readShellProviders = () => {
  const controller = Main.overview.searchController;
  return controller?._searchResults?._providers ?? [];
};
const readIcon = (provider, meta) => {
  const actor = meta.createIcon?.(ICON_SIZE) ?? null;
  const gicon = actor instanceof St.Icon ? actor.gicon : null;
  actor?.destroy();
  if (gicon) return { gicon };
  const appIcon = provider.appInfo?.get_icon();
  return appIcon ? { gicon: appIcon } : FALLBACK_ICON;
};

class ShellOverviewProvider {
  provider;
  cancellable;
  id;
  name;
  constructor(provider, cancellable) {
    this.provider = provider;
    this.cancellable = cancellable;
    this.id = provider.id;
    this.name = provider.appInfo?.get_name() ?? undefined;
  }
  async search(terms) {
    const shellTerms = [...terms];
    const ids = await this.provider.getInitialResultSet(shellTerms, this.cancellable);
    const firstIds =
      this.provider.filterResults?.(ids, RESULTS_PER_PROVIDER) ??
      ids.slice(0, RESULTS_PER_PROVIDER);
    if (firstIds.length === 0 || this.cancellable.is_cancelled()) return [];
    const metas = await this.provider.getResultMetas(firstIds, this.cancellable);
    return metas.map((meta) => ({
      id: meta.id,
      name: meta.name,
      description: meta.description,
      icon: readIcon(this.provider, meta),
      activate: () => this.provider.activateResult(meta.id, shellTerms),
    }));
  }
}

export class ShellOverviewProviderCatalog {
  cancellable = new Gio.Cancellable();
  list() {
    this.cancellable.cancel();
    this.cancellable = new Gio.Cancellable();
    const cancellable = this.cancellable;
    return readShellProviders().map((provider) => new ShellOverviewProvider(provider, cancellable));
  }
  destroy() {
    this.cancellable.cancel();
  }
}
