// A new version of the app, on the Dictation page and in Settings. Without a
// way to update itself (`YAPPR_WITHOUT_UPDATES`) none of it shows.

import { useState } from "react";
import { updates } from "./android";
import { Button, Card, Dialog } from "./parts";
import {
  updateLater,
  updateSeen,
  useUpdate,
  type Update,
  type UpdateProblem,
} from "./phone";

const PROBLEMS: Record<UpdateProblem, string> = {
  offline: "The connection broke off. Check the network, then try again.",
  busy: "GitHub doesn’t answer right now. Try again in an hour.",
  gone: "This version isn’t on GitHub any more. Yappr keeps looking for the next one.",
  space:
    "There isn’t enough free space on this phone. Make some room, then try again.",
  storage: "The download can’t be saved on this phone.",
  damaged: "The download arrived incomplete. Try again.",
  "not-genuine":
    "The download isn’t signed by Yappr’s makers, so it was thrown away.",
  "wrong-app": "The download isn’t a newer Yappr, so it was thrown away.",
  "other-key":
    "The Yappr on this phone was built by someone else. Get the new version from the same place as this one.",
  "too-old": "This version doesn’t run on this phone any more.",
  blocked: "This phone doesn’t allow it. Someone may have locked that setting.",
  unverified: "Android couldn’t check who made this version. Try again later.",
  android: "Android couldn’t install it. Try again.",
};

/** Those where the next try can only end the same way. */
const FINAL: UpdateProblem[] = ["other-key", "too-old", "wrong-app"];

/** One card for whatever there is to know about it, or nothing. */
export const UpdateCard = ({
  quiet,
}: {
  /** Not for someone who said "Later". */
  quiet?: boolean;
}) => {
  const now = useUpdate();
  const [asking, setAsking] = useState(false);

  if (!now) return null;
  const start = () => {
    if (updates?.allowed()) updates.install();
    else setAsking(true);
  };
  return (
    <>
      <What now={now} quiet={quiet} onStart={start} />
      {asking && (
        <Dialog
          title="Let Yappr install its updates"
          yes="Go on"
          no="Not now"
          look="main"
          onNo={() => setAsking(false)}
          onYes={() => {
            setAsking(false);
            updates?.install();
          }}
        >
          Android will ask whether Yappr may install apps. Yappr only installs
          its own updates, and Android asks you before each one. If you’d rather
          not allow it, you can still get new versions from GitHub yourself.
        </Dialog>
      )}
    </>
  );
};

const What = ({
  now,
  quiet,
  onStart,
}: {
  now: Update;
  quiet?: boolean;
  onStart: () => void;
}) => {
  const { offer, step, problem, updated } = now;
  if (updated) {
    return (
      <Card
        face="laughing"
        title={`Yappr ${updated.version} is on your phone`}
        action={
          <Button size="small" onClick={() => void updateSeen()}>
            Good
          </Button>
        }
      >
        <News lines={updated.news} />
      </Card>
    );
  }
  if (!offer) return null;
  const name = `Yappr ${offer.version}`;
  if (step) {
    const [title, below] = {
      downloading: [`Downloading ${name}`, `${step.percent ?? 0} %`],
      checking: [`Checking ${name}`, "Whether it really comes from its makers"],
      waiting: [`${name} is ready`, "It waits until you have your text"],
      installing: [
        "Android asks you now",
        "Yappr closes for the update. Your settings, history and computers stay.",
      ],
    }[step.at];
    return (
      <Card
        face="calm"
        title={title}
        action={
          <Button size="small" onClick={() => updates?.cancel()}>
            Cancel
          </Button>
        }
      >
        {step.at === "downloading" && (
          <span className="bar" aria-hidden>
            <i style={{ width: `${step.percent ?? 0}%` }} />
          </span>
        )}
        {below}
      </Card>
    );
  }
  if (quiet && now.later) return null;
  const later = quiet && (
    <Button look="plain" size="small" onClick={() => void updateLater()}>
      Later
    </Button>
  );
  if (problem) {
    return (
      <Card
        title={`${name} isn’t installed`}
        action={
          <span className="choices">
            {!FINAL.includes(problem) && (
              <Button size="small" onClick={onStart}>
                Try again
              </Button>
            )}
            {later}
          </span>
        }
      >
        {PROBLEMS[problem]}
      </Card>
    );
  }
  const size = Math.max(1, Math.round(offer.size / 1_000_000));
  return (
    <Card
      face="calm"
      title={now.downloaded ? `${name} is downloaded` : `${name} is here`}
      action={
        <span className="choices">
          <Button look="main" size="small" onClick={onStart}>
            {now.downloaded ? "Install" : `Update (${size} MB)`}
          </Button>
          {later}
        </span>
      }
    >
      <News lines={offer.news} />
    </Card>
  );
};

const News = ({ lines }: { lines: string[] }) => (
  <span className="news">
    {lines.length > 0
      ? lines.map((line) => <span key={line}>{line}</span>)
      : "Small improvements."}
  </span>
);
