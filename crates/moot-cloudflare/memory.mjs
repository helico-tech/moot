// One timer keeps Server from sleeping during a browser step. It cannot prevent eviction.
// The deadline is absolute: an unrelated request must not renew it.
export class MemoryLease {
  #timer;
  until = 0;

  holdUntil(deadline) {
    const now = Date.now();
    const until = deadline > now ? deadline : 0;
    if (this.until === until) return;
    clearTimeout(this.#timer);
    this.until = until;
    if (until) this.#timer = setTimeout(() => { this.until = 0; }, until - now);
  }
}
