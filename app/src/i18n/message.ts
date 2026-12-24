import type { ParseKeys, TFunction } from "i18next";

export type Param = number | string | Message | Message[];

/**
 * Text that is translated when it is shown, so it follows a change of the language. The backend
 * sends all of its texts like this, see `message.rs`.
 */
export interface Message {
  id: string;
  params?: Record<string, Param>;
}

/** Plain strings are shown as they are, like the errors of the system. */
export type Text = string | Message;

/** A message of the frontend. */
export function message(id: ParseKeys, params?: Record<string, Param>): Message {
  return { id, params };
}

function isMessage(value: unknown): value is Message {
  return (
    typeof value === "object" &&
    value !== null &&
    "id" in value &&
    typeof value.id === "string"
  );
}

/** For what is caught: messages of the backend, and errors from anywhere else. */
export function errorText(error: unknown): Text {
  return isMessage(error) ? error : String(error);
}

function translateParam(t: TFunction, param: Param): number | string {
  if (typeof param === "number") return param;
  if (Array.isArray(param)) return param.map((m) => translate(t, m)).join(", ");
  return translate(t, param);
}

export function translate(t: TFunction, text: Text): string {
  if (typeof text === "string") return text;
  const params = Object.entries(text.params ?? {}).map(([name, param]) => [
    name,
    translateParam(t, param),
  ]);
  // The ids of the backend are only known at runtime, `npm run lint` checks them
  return t(text.id as ParseKeys, Object.fromEntries(params)) as string;
}
