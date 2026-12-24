export class SelectionCursor {
  size = 0;
  current = -1;
  get index() {
    return this.current;
  }
  reset(size) {
    this.size = size;
    this.current = size > 0 ? 0 : -1;
  }
  move(delta) {
    if (this.size === 0) return;
    this.current = (((this.current + delta) % this.size) + this.size) % this.size;
  }
  select(index) {
    if (index < 0 || index >= this.size) return;
    this.current = index;
  }
}
