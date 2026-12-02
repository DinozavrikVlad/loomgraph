import { Store } from "./store";
import * as util from "./util";
import express from "express";

export interface Named {
  name(): string;
}

export class FileStore extends Store implements Named {
  name(): string {
    return util.clean(this.path);
  }
}

export function open(path: string): Store {
  const store = new Store(path);
  store.save();
  express();
  return store;
}
