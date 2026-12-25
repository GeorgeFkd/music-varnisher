import { useState, type InputHTMLAttributes } from "react";

export interface DraftInputProps
  extends Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "onChange"> {
  value: string;
  /** When leaving the field or pressing Enter, only if the text was changed */
  onCommit: (value: string) => void;
}

/** Every change of a folder checks it again, which would be too much for every key. */
export function DraftInput({ value, onCommit, ...props }: DraftInputProps) {
  const [draft, setDraft] = useState<string | null>(null);

  function commit() {
    if (draft !== null && draft.trim() !== value) onCommit(draft.trim());
    setDraft(null);
  }

  return (
    <input
      {...props}
      value={draft ?? value}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") commit();
        if (e.key === "Escape") setDraft(null);
      }}
    />
  );
}
