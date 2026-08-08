import type { AppError } from "../types";

export function ErrorNotice({ error, onDismiss }: { error: AppError; onDismiss: () => void }) {
  return <button className="notice error" onClick={onDismiss}>{error.message}<small>{error.code}</small></button>;
}
