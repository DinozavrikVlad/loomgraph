import { Store } from "./store";
import * as util from "./util";
// @ts-expect-error: a package from outside, not installed here
import express from "express";
import { MAX_PATH, separators } from "./util";

export interface Named {
  name(): string;
}

export class FileStore extends Store implements Named {
  name(): string {
    return util.clean(this.path);
  }
}

export function open(path: string): Store {
  const store = new Store(path.slice(0, MAX_PATH));
  util.MAX_PATH;
  store.save();
  express();
  return store;
}

export function split(path: string): string[] {
  return path.split(separators[0]).concat(util.separators, { separators }.separators);
}
