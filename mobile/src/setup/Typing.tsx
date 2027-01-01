// Turning on the bubble and the keyboard. Both are in Android's own settings,
// which the app can only open.

import { useState } from "react";
import { setup, useStatus } from "../android";
import { Button, Icon, Round, Row, Tag } from "../parts";

/** `alone`: no computer is paired. */
export const Typing = ({ alone }: { alone: boolean }) => {
  const status = useStatus();
  const [grey, setGrey] = useState(false);
  return (
    <>
      <div className="rows">
        <Row
          left={<Round name="mic" />}
          title="Microphone"
          below="Choose “While using the app”"
          right={
            status.microphone ? (
              <Tag tone="live">allowed</Tag>
            ) : (
              <Button
                size="small"
                onClick={() => setup?.requestPermission("microphone")}
              >
                Allow
              </Button>
            )
          }
        />
        <Row
          left={<Round name="bubble" />}
          title="Bubble"
          below="Next to every text field. Tap it to speak, or hold it"
          right={
            status.bubbleEnabled ? (
              <Tag tone="live">on</Tag>
            ) : (
              <Button size="small" onClick={() => setup?.openBubbleSettings()}>
                Turn on
              </Button>
            )
          }
        />
        <Row
          left={<Round name="keyboard" />}
          title="Keyboard"
          below="Letters, with a microphone above them. For everything you write"
          right={
            status.keyboardEnabled ? (
              <Tag tone="live">on</Tag>
            ) : (
              <Button
                size="small"
                onClick={() => setup?.openKeyboardSettings()}
              >
                Turn on
              </Button>
            )
          }
        />
      </div>
      {!status.bubbleEnabled && (
        <button
          type="button"
          className="more"
          aria-expanded={grey}
          onClick={() => setGrey(!grey)}
        >
          Is the switch for the bubble grey?
        </button>
      )}
      {!status.bubbleEnabled && grey && (
        <div className="card">
          <span className="lines">
            <span className="below">
              Android does that with apps that aren’t from its store. Tap the
              grey switch once, so that Android shows its notice. Then open the
              app info, tap the three dots at the top and choose “Allow
              restricted settings”.
            </span>
            <Button size="small" onClick={() => setup?.openAppSettings()}>
              Open app info
            </Button>
          </span>
        </div>
      )}
      {(status.bubbleEnabled || status.keyboardEnabled) &&
        status.microphone && (
          <>
            <textarea
              className="input try"
              rows={3}
              placeholder="Tap here to try it"
            />
            {status.keyboardEnabled && !status.keyboardSelected && (
              <button
                type="button"
                className="more"
                onClick={() => setup?.showKeyboardPicker()}
              >
                <Icon name="keyboard" size={18} /> Choose the Yappr keyboard
              </button>
            )}
          </>
        )}
      <p className="soft">
        Android warns about both. The bubble only looks at whether you’re in a
        text field. What you type stays on this phone.{" "}
        {alone
          ? "What you say does too, until you connect a computer."
          : "Only your voice goes out, to your own computer."}
      </p>
    </>
  );
};
