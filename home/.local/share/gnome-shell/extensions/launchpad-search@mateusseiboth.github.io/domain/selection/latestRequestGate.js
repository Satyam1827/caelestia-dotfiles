export class LatestRequestGate {
  latest = 0;
  next() {
    this.latest += 1;
    return this.latest;
  }
  isCurrent(token) {
    return token === this.latest;
  }
  invalidate() {
    this.latest += 1;
  }
}
