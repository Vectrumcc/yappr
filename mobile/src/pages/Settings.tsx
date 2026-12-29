import { getVersion } from "@tauri-apps/api/app";
import { useEffect, useState } from "react";
import { setup, useStatus } from "../android";
import { Dots } from "../Dots";
import { Languages, nameOf } from "../Languages";
import {
  Button,
  Dialog,
  Icon,
  Page,
  Round,
  Row,
  Section,
  Tag,
  Toggle,
} from "../parts";
import { changeSettings, unpair, type Snapshot } from "../phone";

const LINKS = {
  unpaired: ["danger", "not paired"],
  connecting: ["ring", "connecting"],
  connected: ["live", "connected"],
  off: ["ring", "off"],
  "not-paired": ["danger", "pair it again"],
  "wrong-computer": ["danger", "pair it again"],
  "phone-too-old": ["danger", "update this phone"],
  "computer-too-old": ["danger", "needs an update"],
} as const;

export const Settings = ({
  now,
  onTyping,
}: {
  now: Snapshot;
  onTyping: () => void;
}) => {
  const status = useStatus();
  const [forgetting, setForgetting] = useState(false);
  const [picking, setPicking] = useState(false);
  const [spoken, setSpoken] = useState("");
  const [version, setVersion] = useState("");
  const { languages } = now.settings;
  useEffect(() => void nameOf(languages).then(setSpoken), [languages]);
  useEffect(() => void getVersion().then(setVersion), []);
  const name = now.computer ?? "your computer";
  const [tone, word] = LINKS[now.link];

  if (picking) {
    return (
      <Page
        title="Languages"
        below="Everything you speak on this phone"
        onBack={() => setPicking(false)}
      >
        <Languages
          chosen={languages}
          onChange={(codes) =>
            void changeSettings(now.settings, { languages: codes })
          }
        />
      </Page>
    );
  }
  return (
    <Page title="Settings">
      <div className="field pair">
        <Person icon="phone" name={now.phone} below="You speak here" />
        <div className="between">
          <Dots height={78} scene="link" />
        </div>
        <Person
          icon={now.laptop ? "laptop" : "computer"}
          name={name}
          below={now.link === "connected" ? "Transcribes here" : word}
          far
        />
      </div>

      <Section>Your computer</Section>
      <div className="rows">
        <Row
          left={<Round name={now.laptop ? "laptop" : "computer"} />}
          title={
            <>
              {name} <Tag tone={tone}>{word}</Tag>
            </>
          }
          below={
            now.version ? `Yappr ${now.version}` : "Turns speech into text"
          }
          right={
            <Button
              look="plain"
              size="small"
              onClick={() => setForgetting(true)}
            >
              Forget
            </Button>
          }
        />
        {status.localNetworkNeeded && !status.localNetwork && (
          <Row
            title="Allow nearby devices"
            below={`Android doesn’t let Yappr reach ${name} yet`}
            right={
              <Button
                size="small"
                onClick={() => setup?.requestPermission("localNetwork")}
              >
                Allow
              </Button>
            }
          />
        )}
      </div>

      <Section>Speaking into other apps</Section>
      <div className="rows">
        <Row
          left={<Round name="bubble" />}
          title="Bubble"
          below={
            status.bubbleEnabled
              ? "Shows up next to text fields"
              : "A microphone next to text fields"
          }
          right={<OnOff on={status.bubbleEnabled} />}
          onClick={onTyping}
        />
        <Row
          left={<Round name="keyboard" />}
          title="Keyboard"
          below={
            status.keyboardEnabled
              ? "Choose it with the keyboard button"
              : "A microphone instead of letters"
          }
          right={<OnOff on={status.keyboardEnabled} />}
          onClick={onTyping}
        />
      </div>

      <Section>Dictation</Section>
      <div className="rows">
        <Row
          title="Languages"
          below={spoken || "Any language"}
          right={<Icon name="forward" size={24} />}
          onClick={() => setPicking(true)}
        />
        <Row
          title="Keep a history"
          below="Only on this phone. Without it, only recordings that failed are kept"
          right={
            <Toggle
              on={now.settings.keep_history}
              label="Keep a history"
              onChange={(on) =>
                void changeSettings(now.settings, { keep_history: on })
              }
            />
          }
        />
      </div>
      <p className="version">Yappr {version}</p>

      {forgetting && (
        <Dialog
          title={`Forget ${name}?`}
          yes="Forget"
          onNo={() => setForgetting(false)}
          onYes={() => {
            setForgetting(false);
            void unpair();
          }}
        >
          To use {name} again, you need a new code from it. There, this phone
          stays in the list under Computers until you remove it.
        </Dialog>
      )}
    </Page>
  );
};

const OnOff = ({ on }: { on: boolean }) =>
  on ? <Tag tone="live">on</Tag> : <Icon name="forward" size={24} />;

const Person = ({
  icon,
  name,
  below,
  far,
}: {
  icon: "phone" | "computer" | "laptop";
  name: string;
  below: string;
  far?: boolean;
}) => (
  <div className={far ? "person far" : "person"}>
    <span>
      <Icon name={icon} size={30} />
    </span>
    <b>{name}</b>
    <small>{below}</small>
  </div>
);
