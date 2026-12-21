export interface GlyphSet {
  em: number;
  asc: number;
  desc: number;
  g: Record<string, [number, string] | null>;
}

/** Draws `text` with glyph outlines from the game's fonts; `scale` multiplies the em height. */
export function GlyphLine({ set, text, height, scale = 1 }: { set: GlyphSet | null; text: string; height: number; scale?: number }) {
  if (!set) return <div style={{ height: height * scale }} />;
  if ([...text].every((ch) => !set.g[ch])) return <div style={{ fontSize: height * scale }}>{text}</div>;
  let x = 0;
  const paths = [];
  for (const ch of text) {
    const g = set.g[ch];
    if (g) {
      if (g[1]) paths.push(<path key={paths.length} transform={`translate(${x} 0)`} d={g[1]} />);
      x += g[0];
    } else x += set.em / 3;
  }
  const top = set.asc + 24;
  const h = set.asc + set.desc + 48;
  return (
    <svg viewBox={`0 ${-top} ${Math.max(1, x)} ${h}`} style={{ height: ((height * h) / set.em) * scale, maxWidth: "100%" }} fill="currentColor" aria-label={text}>
      {paths}
    </svg>
  );
}
