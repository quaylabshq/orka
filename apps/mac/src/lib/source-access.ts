export function sourceAccessMessage(error: string): string {
  return error.replace(
    /(?:Error:\s*)?\b403: Source context is unavailable$/,
    "A linked item is missing or restricted. Check project permissions, then try again.",
  );
}
