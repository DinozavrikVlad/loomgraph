export const clean = (path: string): string => path.trim();

export const MAX_PATH = 255;
const SEP = "/";

export function join(a: string): string {
  return a + SEP;
}

export const separators = ["/", "\\"];
const encoder = new TextEncoder();
let calls = 0;

export function encode(text: string): Uint8Array {
  calls += 1;
  return encoder.encode(text + separators[0]);
}
