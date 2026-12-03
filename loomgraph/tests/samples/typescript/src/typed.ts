import { Store } from "./store";

export class Repo {
  find(): Store {
    return new Store("x");
  }

  save(): void {}
}

export class Cache {
  #store: Store = new Store("y");

  constructor(private readonly repo: Repo) {}

  byField(): void {
    this.#store.save();
  }

  byResult(): void {
    this.repo.find().save();
  }

  privateMethod(): void {
    this.#evict();
  }

  byParameter(fresh: Repo): void {
    fresh.save();
  }

  untyped(other): void {
    other.save();
  }

  async awaited(): Promise<void> {
    const kept = await this.fetch();
    kept.save();
  }

  byNew(): void {
    const made = new Repo();
    made.save();
  }

  async fetch(): Promise<Store> {
    return new Store("z");
  }

  #evict(): void {}
}

export function global(): void {
  // @ts-expect-error: not imported, so no link to util.ts's join
  join("x");
}
