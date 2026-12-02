export class Store {
  constructor(public path: string) {}

  save(): void {
    this.write();
  }

  private write(): void {}
}
