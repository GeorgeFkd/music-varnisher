import { Modal } from "./Modal";

export interface InfoModalProps {
  isOpen: boolean;
  onClose: () => void;
}

export function InfoModal({ isOpen, onClose }: InfoModalProps) {
  return (
    <Modal title="About Music Varnisher" isOpen={isOpen} onClose={onClose}>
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
    </Modal>
  );
}
