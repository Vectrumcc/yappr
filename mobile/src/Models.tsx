// The model on the phone itself, for when no computer can be reached.

import { useState } from "react";
import { Button, Dialog } from "./parts";
import {
  cancelModel,
  deleteModel,
  downloadModel,
  useModels,
  type Model,
  type Snapshot,
} from "./phone";

const megabytes = (bytes: number) => Math.round(bytes / 1_000_000);

const list = (names: string[]) =>
  names.length < 2
    ? names.join("")
    : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;

export const Models = ({ now }: { now: Snapshot }) => {
  const models = useModels();
  const [deleting, setDeleting] = useState<Model | null>(null);
  if (!models) return null;
  const loading = models.some((m) => m.stage === "loading");
  return (
    <>
      <div className="rows">
        {models.map((m) => (
          <One
            key={m.id}
            model={m}
            waits={loading}
            onDelete={() => setDeleting(m)}
          />
        ))}
      </div>
      <p className="soft">
        {loading
          ? "Keep Yappr open until it’s here."
          : now.own.model
            ? "There is room for one. Another one takes its place."
            : "What you say then never leaves this phone."}
      </p>
      {deleting && (
        <Dialog
          title={`Delete ${deleting.name}?`}
          yes="Delete"
          onNo={() => setDeleting(null)}
          onYes={() => {
            setDeleting(null);
            void deleteModel(deleting.id);
          }}
        >
          {now.computers.length > 0
            ? "Without a computer, your recordings wait here then. You can download it again."
            : "This phone can’t turn speech into text then, until you download one again or connect a computer."}
        </Dialog>
      )}
    </>
  );
};

const One = ({
  model: m,
  waits,
  onDelete,
}: {
  model: Model;
  /** Something is being downloaded. */
  waits: boolean;
  onDelete: () => void;
}) => {
  const size = megabytes(m.size);
  const part = m.stage !== "here" && m.have > 0;
  // A connection that has stalled takes a moment to end.
  const [ending, setEnding] = useState(false);
  return (
    <div className="row model">
      <span className="lines">
        <span className="title">{m.name}</span>
        <span className="below">
          {size} MB,{" "}
          {m.languages.length > 0
            ? list(m.languages)
            : `${m.language_count} languages`}
        </span>
        <span className="below">
          {m.lacks.length > 0
            ? `Doesn’t know ${list(m.lacks)}`
            : m.best
              ? `Makes the fewest mistakes${m.slow ? ", but is slow" : ""}`
              : `Smaller, but ${m.slow ? "slower, and " : ""}makes more mistakes`}
        </span>
        {m.problem && <span className="below problem">{m.problem}</span>}
      </span>
      {m.stage === "loading" ? (
        <Button
          size="small"
          busy={ending}
          onClick={() => {
            setEnding(true);
            void cancelModel();
          }}
        >
          {ending ? "Cancelling" : "Cancel"}
        </Button>
      ) : m.stage === "here" ? (
        <Button look="plain" size="small" onClick={onDelete}>
          Delete
        </Button>
      ) : (
        <Button
          look="main"
          size="small"
          busy={waits}
          onClick={() => {
            setEnding(false);
            void downloadModel(m.id);
          }}
        >
          {part ? "Go on" : "Download"}
        </Button>
      )}
      {(m.stage === "loading" || part) && (
        <span className="have">
          <progress aria-label={m.name} max={m.size} value={m.have} />
          <small>
            {megabytes(m.have)} of {size} MB
          </small>
        </span>
      )}
      {m.stage === "absent" && part && !waits && (
        <Button look="plain" size="small" onClick={() => void deleteModel(m.id)}>
          Throw away
        </Button>
      )}
    </div>
  );
};
