// Which languages someone speaks, best first.

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { Icon } from "./parts";

interface Language {
  code: string;
  name: string;
  native: string;
  hello: string;
}

const asked = () => invoke<Language[]>("languages");

/** What the phone is set to, as far as Yappr knows it. */
export const ownLanguages = async (): Promise<string[]> => {
  const known = new Set((await asked()).map((l) => l.code));
  const own = navigator.languages.map((l) => l.split("-")[0].toLowerCase());
  return [...new Set(own)].filter((l) => known.has(l));
};

export const nameOf = async (codes: string[]) => {
  const all = await asked();
  return codes.map((c) => all.find((l) => l.code === c)?.name ?? c).join(", ");
};

export const Languages = ({
  chosen,
  onChange,
}: {
  chosen: string[];
  onChange: (codes: string[]) => void;
}) => {
  const [all, setAll] = useState<Language[]>([]);
  const [search, setSearch] = useState("");
  useEffect(() => void asked().then(setAll), []);

  const wanted = search.trim().toLowerCase();
  const shown = all.filter((l, n) =>
    wanted === ""
      ? n < 11 || chosen.includes(l.code)
      : `${l.name} ${l.native}`.toLowerCase().includes(wanted),
  );
  const flip = (code: string) =>
    onChange(
      chosen.includes(code)
        ? chosen.filter((c) => c !== code)
        : [...chosen, code],
    );
  return (
    <>
      <div className="tiles">
        {shown.map((l) => (
          <button
            key={l.code}
            type="button"
            role="checkbox"
            aria-checked={chosen.includes(l.code)}
            onClick={() => flip(l.code)}
          >
            <span>{l.native}</span>
            {chosen.includes(l.code) && <Icon name="check" size={18} />}
          </button>
        ))}
      </div>
      <input
        className="input"
        type="search"
        placeholder="Another language"
        value={search}
        onChange={(e) => setSearch(e.target.value)}
      />
    </>
  );
};
