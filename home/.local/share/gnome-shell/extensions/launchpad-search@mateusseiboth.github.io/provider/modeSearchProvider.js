export class ModeSearchProvider {
  modes;
  isRemote = false;
  constructor(modes) {
    this.modes = modes;
  }
  answers(mode) {
    return this.modes.includes(mode);
  }
}
