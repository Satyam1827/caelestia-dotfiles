const KNOWN_TERMINALS = [
  { executable: "xdg-terminal-exec", args: [] },
  { executable: "ptyxis", args: ["--"] },
  { executable: "kgx", args: ["--"] },
  { executable: "gnome-terminal", args: ["--"] },
  { executable: "konsole", args: ["-e"] },
  { executable: "kitty", args: [] },
  { executable: "alacritty", args: ["-e"] },
  { executable: "foot", args: [] },
  { executable: "wezterm", args: ["start", "--"] },
  { executable: "xterm", args: ["-e"] },
];
const splitArgs = (execArg) => execArg.split(/\s+/).filter(Boolean);
export const resolveTerminal = (configured, isAvailable) => {
  if (configured.exec && isAvailable(configured.exec)) {
    return { executable: configured.exec, args: splitArgs(configured.execArg) };
  }
  return KNOWN_TERMINALS.find((terminal) => isAvailable(terminal.executable)) ?? null;
};
export const buildTerminalArgv = (terminal, command) => [
  terminal.executable,
  ...terminal.args,
  "sh",
  "-c",
  `${command}; exec "\${SHELL:-sh}"`,
];
