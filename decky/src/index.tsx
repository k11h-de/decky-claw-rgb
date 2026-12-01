import {
  ButtonItem,
  DropdownItem,
  Field,
  PanelSection,
  PanelSectionRow,
  SliderField,
  ToggleField,
  staticClasses,
} from "@decky/ui";
import { callable, definePlugin, toaster } from "@decky/api";
import { useEffect, useRef, useState } from "react";
import { FaLightbulb } from "react-icons/fa";

type Style = "off" | "steady" | "breath" | "cycle" | "wave" | "info";
type Speed = "slow" | "medium" | "fast";

interface Settings {
  style: Style;
  custom: boolean;
  colors: Record<string, string[]>;
  speed: Speed;
  ccw: boolean;
  brightness: number;
}

interface Result {
  ok: boolean;
  message: string;
}

const getSettings = callable<[], Settings>("get_settings");
const applyLights = callable<[settings: Settings, save: boolean], Result>("apply");
const runDiagnose = callable<[], Result>("diagnose");

// How many own colours each effect takes (as in MSI Center M).
const SLOTS: Record<string, number> = { steady: 1, breath: 2, cycle: 3, wave: 4 };
const SPEEDS: Speed[] = ["slow", "medium", "fast"];

const DE = navigator.language?.toLowerCase().startsWith("de");
const T = DE
  ? {
      effect: "Effekt",
      styles: { off: "Aus", steady: "Statisch", breath: "Atmen", cycle: "Farbwechsel", wave: "Welle", info: "Info-Modus" },
      own: "Eigene Farben",
      ownHint: "Aus: MSI-Regenbogen",
      color: "Farbe",
      hue: "Farbton",
      sat: "Sättigung",
      speed: "Tempo",
      speeds: ["Langsam", "Mittel", "Schnell"],
      ccw: "Gegen den Uhrzeigersinn",
      brightness: "Helligkeit",
      save: "Dauerhaft speichern",
      saved: "Im Controller gespeichert",
      diagnose: "Diagnose schreiben",
      diagDone: "Diagnose gespeichert",
      live: "Änderungen werden sofort gesendet (bis zum Neustart).",
      error: "Fehler",
      infoHint: "Farbe zeigt den Controller-Modus: Blau Desktop, Grün Gamepad, Rot MSI.",
    }
  : {
      effect: "Effect",
      styles: { off: "Off", steady: "Steady", breath: "Breathing", cycle: "Colour cycle", wave: "Wave", info: "Info mode" },
      own: "Own colours",
      ownHint: "Off: MSI rainbow",
      color: "Colour",
      hue: "Hue",
      sat: "Saturation",
      speed: "Speed",
      speeds: ["Slow", "Medium", "Fast"],
      ccw: "Counter-clockwise",
      brightness: "Brightness",
      save: "Save permanently",
      saved: "Saved in the controller",
      diagnose: "Write diagnosis",
      diagDone: "Diagnosis saved",
      live: "Changes are sent right away (until restart).",
      error: "Error",
      infoHint: "Colour shows the controller mode: blue desktop, green gamepad, red MSI.",
    };

// ---- colour helpers (hue/saturation sliders <-> hex) ----------------------

function hsvToHex(h: number, s: number): string {
  const c = s / 100;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = 1 - c;
  const [r, g, b] =
    h < 60 ? [c, x, 0] : h < 120 ? [x, c, 0] : h < 180 ? [0, c, x] : h < 240 ? [0, x, c] : h < 300 ? [x, 0, c] : [c, 0, x];
  const to = (v: number) => Math.round((v + m) * 255).toString(16).padStart(2, "0");
  return (to(r) + to(g) + to(b)).toUpperCase();
}

function hexToHs(hex: string): [number, number] {
  const n = parseInt(hex, 16);
  const r = ((n >> 16) & 255) / 255;
  const g = ((n >> 8) & 255) / 255;
  const b = (n & 255) / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const d = max - min;
  let h = 0;
  if (d > 0) {
    if (max === r) h = 60 * (((g - b) / d) % 6);
    else if (max === g) h = 60 * ((b - r) / d + 2);
    else h = 60 * ((r - g) / d + 4);
  }
  if (h < 0) h += 360;
  const s = max === 0 ? 0 : (d / max) * 100;
  return [Math.round(h), Math.round(s)];
}

function Swatch({ hex }: { hex: string }) {
  return (
    <div
      style={{
        width: "2.2em",
        height: "1.2em",
        borderRadius: "4px",
        background: `#${hex}`,
        border: "1px solid rgba(255,255,255,0.3)",
      }}
    />
  );
}

// ---- panel -------------------------------------------------------------------

function Content() {
  const [s, setS] = useState<Settings | null>(null);
  const [status, setStatus] = useState<string>("");
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => {
    getSettings().then(setS);
  }, []);

  const send = async (next: Settings, save: boolean) => {
    const r = await applyLights(next, save);
    const last = r.message.split("\n").filter(Boolean).pop() ?? "";
    setStatus(r.ok ? last : `${T.error}: ${last}`);
    if (save && r.ok) toaster.toast({ title: "Claw RGB", body: T.saved });
    if (!r.ok) toaster.toast({ title: "Claw RGB", body: `${T.error}: ${last}` });
  };

  // Every change goes to the controller (RAM) shortly after the last slider move.
  const update = (patch: Partial<Settings>) => {
    if (!s) return;
    const next = { ...s, ...patch };
    setS(next);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => send(next, false), 400);
  };

  const setColor = (slot: number, hex: string) => {
    if (!s) return;
    const list = [...(s.colors[s.style] ?? [])];
    list[slot] = hex;
    update({ colors: { ...s.colors, [s.style]: list } });
  };

  if (!s) return <PanelSection>…</PanelSection>;

  const slots = SLOTS[s.style] ?? 0;
  const hasSpeed = s.style === "breath" || s.style === "cycle" || s.style === "wave";
  const styleOptions = (Object.keys(T.styles) as Style[]).map((k) => ({ data: k, label: T.styles[k] }));

  return (
    <>
      <PanelSection title={T.effect}>
        <PanelSectionRow>
          <DropdownItem
            rgOptions={styleOptions}
            selectedOption={s.style}
            onChange={(o) => update({ style: o.data as Style })}
          />
        </PanelSectionRow>
        {slots > 0 && (
          <PanelSectionRow>
            <ToggleField
              label={T.own}
              description={T.ownHint}
              checked={s.custom}
              onChange={(v) => update({ custom: v })}
            />
          </PanelSectionRow>
        )}
        {s.style === "info" && (
          <PanelSectionRow>
            <Field description={T.infoHint} />
          </PanelSectionRow>
        )}
      </PanelSection>

      {slots > 0 && s.custom && (
        <PanelSection title={T.color}>
          {Array.from({ length: slots }, (_, i) => {
            const hex = s.colors[s.style]?.[i] ?? "FFFFFF";
            const [h, sat] = hexToHs(hex);
            return (
              <div key={`${s.style}-${i}`}>
                <PanelSectionRow>
                  <Field label={`${T.color} ${i + 1}`}>
                    <Swatch hex={hex} />
                  </Field>
                </PanelSectionRow>
                <PanelSectionRow>
                  <SliderField
                    label={T.hue}
                    value={h}
                    min={0}
                    max={359}
                    step={1}
                    onChange={(v) => setColor(i, hsvToHex(v, sat))}
                  />
                </PanelSectionRow>
                <PanelSectionRow>
                  <SliderField
                    label={T.sat}
                    value={sat}
                    min={0}
                    max={100}
                    step={5}
                    onChange={(v) => setColor(i, hsvToHex(h, v))}
                  />
                </PanelSectionRow>
              </div>
            );
          })}
        </PanelSection>
      )}

      <PanelSection>
        {hasSpeed && (
          <PanelSectionRow>
            <SliderField
              label={T.speed}
              value={SPEEDS.indexOf(s.speed)}
              min={0}
              max={2}
              step={1}
              notchCount={3}
              notchLabels={T.speeds.map((l, i) => ({ notchIndex: i, label: l }))}
              onChange={(v) => update({ speed: SPEEDS[v] })}
            />
          </PanelSectionRow>
        )}
        {s.style === "wave" && (
          <PanelSectionRow>
            <ToggleField label={T.ccw} checked={s.ccw} onChange={(v) => update({ ccw: v })} />
          </PanelSectionRow>
        )}
        {s.style !== "off" && (
          <PanelSectionRow>
            <SliderField
              label={T.brightness}
              value={s.brightness}
              min={0}
              max={100}
              step={10}
              showValue
              onChange={(v) => update({ brightness: v })}
            />
          </PanelSectionRow>
        )}
        <PanelSectionRow>
          <ButtonItem layout="below" onClick={() => send(s, true)}>
            {T.save}
          </ButtonItem>
        </PanelSectionRow>
        <PanelSectionRow>
          <Field description={status || T.live} />
        </PanelSectionRow>
        <PanelSectionRow>
          <ButtonItem
            layout="below"
            onClick={async () => {
              const r = await runDiagnose();
              setStatus(r.ok ? `${T.diagDone}: ~/claw-diagnose.txt` : `${T.error}: ${r.message}`);
            }}
          >
            {T.diagnose}
          </ButtonItem>
        </PanelSectionRow>
      </PanelSection>
    </>
  );
}

export default definePlugin(() => ({
  name: "Claw RGB",
  titleView: <div className={staticClasses.Title}>Claw RGB</div>,
  content: <Content />,
  icon: <FaLightbulb />,
  onDismount() {},
}));
