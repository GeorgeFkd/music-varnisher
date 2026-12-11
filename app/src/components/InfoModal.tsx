import { useEffect } from "react";

export interface InfoModalProps {
  isOpen: boolean;
  onClose: () => void;
}

export function InfoModal({ isOpen, onClose }: InfoModalProps) {
  useEffect(() => {
    if (!isOpen) return;

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        onClose();
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isOpen, onClose]);

  if (!isOpen) return null;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="info-modal-title"
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          onClose();
        }
      }}
    >
      <div>
        <header>
          <h2 id="info-modal-title">About Music Varnisher</h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close modal"
          >
            Close
          </button>
        </header>

        <div>
          <p>
            Music Varnisher scans your source folder, builds an editable plan,
            and applies changes only when you click <strong>Execute</strong>.
          </p>

          <ul>
            <li>
              <strong>Stable hash IDs:</strong> Subfolders and tracks use
              deterministic hex IDs derived from relative paths and filenames so
              edits stay matched across re-scans.
            </li>
            <li>
              <strong>Pinned fields:</strong> Editing a subfolder&apos;s
              artist or album marks that field as pinned so recalculating the
              plan will not overwrite your manual value.
            </li>
            <li>
              <strong>Safe preview first:</strong> Nothing is copied, moved, or
              tagged on disk until you run the calculated plan.
            </li>
          </ul>
        </div>

        <footer>
          <button type="button" onClick={onClose}>
            Got it
          </button>
        </footer>
      </div>
    </div>
  );
}
