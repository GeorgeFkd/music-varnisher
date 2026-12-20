import type { ReactNode } from "react";
import styles from "./NameChoices.module.css";

export interface NameChoicesProps<T extends string> {
  label: ReactNode;
  names: readonly T[];
  selected: string | null;
  onPick: (name: T) => void;
  /** How a choice is displayed, the name itself by default */
  labelOf?: (name: T) => string;
}

export function NameChoices<T extends string>({
  label,
  names,
  selected,
  onPick,
  labelOf = (name) => name,
}: NameChoicesProps<T>) {
  return (
    <div className={styles.conflict}>
      <span>{label}</span>
      {names.map((name) => (
        <button
          key={name}
          type="button"
          className={styles.conflictName}
          aria-pressed={selected === name}
          onClick={() => onPick(name)}
        >
          {labelOf(name)}
        </button>
      ))}
    </div>
  );
}
