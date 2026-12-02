import { Base } from "./base.js";
import path from "node:path";

export class Report extends Base {
  render() {
    return this.title() + path.sep;
  }
}

export function run() {
  const report = new Report();
  report.render();
}
