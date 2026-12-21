import { Section } from "../../components/Section";
import { ParamPanel } from "../../features/ParamPanel";
import { useStore } from "../../state/store";
import { CustomFontCard } from "./CustomFontCard";
import { FontPreview } from "./FontPreview";
import s from "./Fonts.module.css";

/** Font size sliders with a live preview, or the per-position editor when custom fonts are on. */
export function FontsCard() {
  const model = useStore((x) => x.model)!;
  useStore((x) => x.rev);
  return (
    <Section>
      <div className={s.card}>
        {model.sel.has("base-custom") ? (
          <CustomFontCard />
        ) : (
          <>
            <ParamPanel kitId="base" />
            <FontPreview />
          </>
        )}
      </div>
    </Section>
  );
}
