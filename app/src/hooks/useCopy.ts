import { useEffect, useState } from "react";

export type CopyState = "copy" | "copied" | "failed";

const RESET_AFTER_MS = 2000;

/** Copies to the clipboard, and says for a moment whether it worked. */
export function useCopy() {
  const [state, setState] = useState<CopyState>("copy");

  useEffect(() => {
    if (state === "copy") return;
    const timer = setTimeout(() => setState("copy"), RESET_AFTER_MS);
    return () => clearTimeout(timer);
  }, [state]);

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setState("copied");
    } catch {
      setState("failed");
    }
  }

  return { state, copy };
}
