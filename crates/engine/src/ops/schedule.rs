use super::{Action, Ctx, Op, Phase, Source};

pub struct Scheduled {
    pub(super) source: Source,
    pub(super) phase: Phase,
    pub(super) action: Action,
}

impl Scheduled {
    pub fn for_kit<O: Op>(kit: &str, config: O::Config) -> Self {
        Self {
            source: Source {
                operation: O::NAME,
                kits: vec![kit.into()],
            },
            phase: O::PHASE,
            action: Box::new(move |ctx| O::apply(&config, ctx)),
        }
    }
}

impl Ctx<'_, '_> {
    pub fn uses_custom_fonts(&self) -> bool {
        self.kits.iter().any(|kit| kit.id == "base-custom")
    }
}
