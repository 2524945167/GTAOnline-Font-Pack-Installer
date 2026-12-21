import type { ReactElement } from "react";
import { PRICEDOWN } from "./pricedown";

/** Drawn 1:1 in 1920x1080 HUD coordinates from in-game references; `box` is the visible crop. */
interface Art {
  box: [x: number, y: number, w: number, h: number];
  draw(colour: string, other: ColourOf): ReactElement;
}

/** Current colour of another HUD parameter, for previews that show two of them together. */
export type ColourOf = (paramId: string, fallback: string) => string;

const GREEN = "#72cc72";
const BLUE = "#5db6e5";
const range = (n: number) => Array.from({ length: n }, (_, i) => i);

const polar = (cx: number, cy: number, r: number, deg: number) => {
  const a = (deg * Math.PI) / 180;
  return `${(cx + r * Math.sin(a)).toFixed(1)} ${(cy - r * Math.cos(a)).toFixed(1)}`;
};

function Minimap() {
  return <rect x="30" y="900" width="282" height="186" fill="#55585c" fillOpacity=".92" />;
}

function PlayerArrow({ x, y }: { x: number; y: number }) {
  return <path d={`m${x} ${y}-10 20 10-6 10 6z`} fill="#e9e9ea" stroke="#1a1a1a" strokeWidth="2" strokeLinejoin="round" />;
}

function Bars({ health, armour, healthColour = GREEN, armourColour = BLUE }: { health: number; armour: number; healthColour?: string; armourColour?: string }) {
  return (
    <>
      <rect x="30" y="1090" width="140" height="9" fill="#1d3a20" />
      <rect x="30" y="1090" width={140 * health} height="9" fill={healthColour} />
      <rect x="172" y="1090" width="140" height="9" fill="#18283f" />
      <rect x="172" y="1090" width={140 * armour} height="9" fill={armourColour} />
    </>
  );
}

function Money({ text, baseline, colour }: { text: string; baseline: number; colour: string }) {
  const right = 1890;
  const scale = 36 / 162;
  const chars = [...text];
  const starts = chars.map((_, i) => chars.slice(0, i).reduce((sum, c) => sum + PRICEDOWN[c][0], 0));
  const width = chars.reduce((sum, c) => sum + PRICEDOWN[c][0], 0);
  return (
    <g
      transform={`translate(${(right - width * scale).toFixed(1)} ${baseline}) scale(${scale.toFixed(4)})`}
      fill={colour}
      stroke="#05060a"
      strokeWidth="24"
      strokeLinejoin="round"
      paintOrder="stroke"
    >
      {chars.map((c, i) => (
        <path key={i} transform={`translate(${starts[i]} 0)`} d={PRICEDOWN[c][1]} />
      ))}
    </g>
  );
}

function Cash({ wallet, bank }: { wallet: string; bank: string }) {
  return (
    <>
      <Money text="$123456789" baseline={58} colour={wallet} />
      <Money text="$987654321" baseline={110} colour={bank} />
    </>
  );
}

const playerList: Art = {
  box: [-10, 5, 530, 258],
  draw: (c) => (
    <>
      <rect x="33" y="17" width="444" height="38" fill="#000" fillOpacity=".72" />
      {range(5).map((i) => {
        const y = 56 + i * 39.2;
        return (
          <g key={i}>
            <rect x="33" y={y} width="39" height="38" fill="#141414" />
            <rect x="72" y={y} width="405" height="38" fill={c} fillOpacity=".86" />
            <rect x="72" y={y} width="5" height="38" fill="#fff" fillOpacity=".28" />
            <rect x={[214, 170, 183, 176, 181][i]} y={y + 8} width={[56, 56, 54, 50, 56][i]} height="23" fill="#f4f4f4" />
            <circle cx="456" cy={y + 19} r="15" fill="#0d1628" stroke="#e8e8e8" strokeWidth="2" />
          </g>
        );
      })}
    </>
  ),
};

const wheel: Art = {
  box: [600, 120, 806, 690],
  draw: (c) => {
    const [cx, cy, outer, inner] = [1003, 466, 316, 196];
    const at = (r: number, deg: number) => polar(cx, cy, r, deg);
    const rim = outer - 6;
    return (
      <>
        <circle cx={cx} cy={cy} r={(outer + inner) / 2} fill="none" stroke="#1c1d20" strokeOpacity=".62" strokeWidth={outer - inner} />
        <circle cx={cx} cy={cy} r={outer} fill="none" stroke="#000" strokeOpacity=".3" strokeWidth="3" />
        <path
          d={`M${at(outer, 157.5)}A${outer} ${outer} 0 0 1 ${at(outer, 202.5)}L${at(inner, 202.5)}A${inner} ${inner} 0 0 0 ${at(inner, 157.5)}Z`}
          fill={c}
          fillOpacity=".5"
        />
        {range(8).map((i) => (
          <path key={i} d={`M${at(inner, 22.5 + i * 45)}L${at(outer, 22.5 + i * 45)}`} stroke="#d2d2d2" strokeOpacity=".32" strokeWidth="3" />
        ))}
        <path d={`M${at(rim, 158.5)}A${rim} ${rim} 0 0 1 ${at(rim, 201.5)}`} fill="none" stroke={c} strokeWidth="12" />
        <g stroke={c} fill="none" strokeWidth="4.5" strokeLinecap="round" strokeLinejoin="round">
          <path d="M963 396h-26m10-9-10 9 10 9" />
          <path d="M1043 396h26m-10-9 10 9-10 9" />
        </g>
      </>
    );
  },
};

const rank: Art = {
  box: [690, -40, 620, 164],
  draw: (c) => {
    const width = (435 - 9 * 4) / 10;
    return (
      <>
        {[740, 1260].map((x) => (
          <g key={x}>
            <circle cx={x} cy="42" r="24" fill="#0b1426" fillOpacity=".9" />
            <g fill="none" stroke={c} strokeWidth="2.6">
              <circle cx={x} cy="42" r="22" />
              <ellipse cx={x} cy="42" rx="10" ry="22" />
              <path d={`M${x - 22} 42h44M${x - 18} 30h36M${x - 18} 54h36`} strokeWidth="2" />
            </g>
          </g>
        ))}
        {range(10).map((i) => (
          <rect
            key={i}
            x={783 + i * (width + 4)}
            y="37"
            width={width}
            height="11"
            fill={i < 9 ? c : "#14203a"}
            fillOpacity={i < 9 ? undefined : 0.8}
          />
        ))}
      </>
    );
  },
};

const armour: Art = {
  box: [-60, 888, 430, 222],
  draw: (c) => (
    <>
      <Minimap />
      <PlayerArrow x={168} y={1038} />
      <Bars health={1} armour={0.5} armourColour={c} />
    </>
  ),
};

const healthAndCash: Art = {
  box: [-60, 888, 720, 222],
  draw: (c, other) => (
    <>
      <Minimap />
      <PlayerArrow x={168} y={1038} />
      <Bars health={0.5} armour={0.7} healthColour={c} />
      <g transform="translate(-1240 922)">
        <Cash wallet={c} bank={other("hudSlotGreenLight", "#b9e6b9")} />
      </g>
    </>
  ),
};

const bankBalance: Art = {
  box: [1530, 4, 400, 124],
  draw: (c, other) => <Cash wallet={other("hudSlotGreen", GREEN)} bank={c} />,
};

const waypoint: Art = {
  box: [-60, 888, 430, 222],
  draw: (c) => (
    <>
      <Minimap />
      <path d="M175 930V1040" stroke={c} strokeWidth="11" strokeLinecap="round" />
      <g transform="translate(175 926)" stroke="#1a1a1a" strokeWidth="2">
        <path d="M-5-12a5 5 0 0 1 10 0v7h7a5 5 0 0 1 0 10H5v7a5 5 0 0 1-10 0V5h-7a5 5 0 0 1 0-10h7z" fill={c} />
        <path d="M0-6v12M-6 0h12" strokeWidth="2.4" fill="none" />
      </g>
      <PlayerArrow x={172} y={1036} />
      <Bars health={1} armour={1} />
    </>
  ),
};

const lowHealth: Art = {
  box: [-60, 888, 430, 222],
  draw: (c) => (
    <>
      <Minimap />
      <PlayerArrow x={168} y={1038} />
      <rect x="30" y="1090" width="140" height="9" fill={c} fillOpacity=".42" />
      <rect x="30" y="1090" width={140 * 0.22} height="9" fill={c} />
      <rect x="172" y="1090" width="140" height="9" fill="#18283f" />
      <rect x="172" y="1090" width={140 * 0.35} height="9" fill={BLUE} />
    </>
  ),
};

const banner: Art = {
  box: [6, 4, 519, 254],
  draw: (c) => (
    <>
      <defs>
        <clipPath id="hud-banner-clip">
          <rect x="16" y="12" width="499" height="110" />
        </clipPath>
        <linearGradient id="hud-banner-sheen" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#fff" stopOpacity=".16" />
          <stop offset=".55" stopColor="#fff" stopOpacity="0" />
          <stop offset="1" stopColor="#000" stopOpacity=".1" />
        </linearGradient>
      </defs>
      <rect x="16" y="12" width="499" height="110" fill={c} />
      <rect x="16" y="12" width="499" height="110" fill="url(#hud-banner-sheen)" />
      <g clipPath="url(#hud-banner-clip)" fill="none" stroke="#fff" strokeOpacity=".3" strokeWidth="8">
        <circle cx="452" cy="70" r="68" />
        <ellipse cx="452" cy="70" rx="30" ry="68" />
        <path d="M384 70h136M392 38h120M392 102h120M452 2v136" />
      </g>
      <rect x="16" y="122" width="499" height="44" fill="#000" fillOpacity=".88" />
      <rect x="16" y="166" width="499" height="43" fill="#e6e6e6" />
      {range(6).map((i) => (
        <rect key={i} x="16" y={209 + i * 43} width="499" height="43" fill="#000" fillOpacity=".56" />
      ))}
    </>
  ),
};

const jobTheme: Art = {
  box: [6, 110, 1021, 300],
  draw: (c) => (
    <>
      <rect x="16" y="120" width="496" height="44" fill={c} />
      <rect x="518" y="120" width="499" height="44" fill={c} />
      <rect x="16" y="166" width="496" height="44" fill="#ececec" />
      {range(8).map((i) => (
        <rect key={i} x="16" y={213 + i * 47} width="496" height="44" fill="#0c0c0c" fillOpacity=".78" />
      ))}
      <rect x="518" y="166" width="499" height="42" fill="#141414" fillOpacity=".9" />
      <rect x="518" y="166" width="4" height="42" fill={c} />
      <rect x="863" y="174" width="55" height="26" rx="7" fill={c} />
      {range(8).map((i) => (
        <rect key={i} x="518" y={211 + i * 47} width="499" height="44" fill="#000" fillOpacity=".22" />
      ))}
    </>
  ),
};

/** Keyed by the colour parameter each preview belongs to. */
export const HUD_ART: Partial<Record<string, Art>> = {
  wheel,
  rank,
  playerlist: playerList,
  hudSlotFriendly: playerList,
  hudSlotBlue: armour,
  hudSlotGreen: healthAndCash,
  hudSlotGreenLight: bankBalance,
  hudSlotWaypoint: waypoint,
  hudLowHealth: lowHealth,
  banner,
  freemodeDark: jobTheme,
};
