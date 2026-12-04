import { separators } from "./util";

// A parameter carries the imported name: no read of it in this file
export function pick(separators: string[]): string {
  return separators[0];
}

export const first = separators[0];
