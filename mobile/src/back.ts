// Android's back gesture closes what is open, and only then the app. It goes
// back in the page's own history, so whatever opens leaves a step there.

import { useEffect, useRef } from "react";

export const useBack = (close: () => void, open = true) => {
  const latest = useRef(close);
  latest.current = close;
  useEffect(() => {
    if (!open) return;
    let gone = false;
    history.pushState(null, "");
    const back = () => {
      gone = true;
      latest.current();
    };
    window.addEventListener("popstate", back, { once: true });
    return () => {
      window.removeEventListener("popstate", back);
      // Closed with a button: the step isn't needed any more.
      if (!gone) history.back();
    };
  }, [open]);
};
