export const clean = (path: string): string => path.trim();

export const MAX_PATH = 255;
const SEP = "/";

export function join(a: string): string {
  return a + SEP;
}
