import Gio from "gi://Gio";
import GLib from "gi://GLib";
import * as Util from "resource:///org/gnome/shell/misc/util.js";

import { buildTerminalArgv, resolveTerminal } from "../../domain/terminal/terminalResolver.js";
const TERMINAL_SCHEMA = "org.gnome.desktop.default-applications.terminal";
const ShellUtil = Util;

export class TerminalNotFoundError extends Error {
  constructor() {
    super("No terminal emulator found.");
    this.name = new.target.name;
  }
}

export class ShellCommandRunner {
  terminalSettings = new Gio.Settings({ schema_id: TERMINAL_SCHEMA });
  runInTerminal(command) {
    const terminal = resolveTerminal(
      {
        exec: this.terminalSettings.get_string("exec"),
        execArg: this.terminalSettings.get_string("exec-arg"),
      },
      (binary) => GLib.find_program_in_path(binary) !== null,
    );
    if (!terminal) throw new TerminalNotFoundError();
    ShellUtil.trySpawn(buildTerminalArgv(terminal, command));
  }
  runInBackground(command) {
    ShellUtil.trySpawn(["sh", "-c", command]);
  }
}
