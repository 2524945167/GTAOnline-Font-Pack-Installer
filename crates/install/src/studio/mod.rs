mod files;
mod game;
mod pack;
mod test_compose;

pub use files::{Studio, StudioEntry, StudioFile, StudioKit};
pub use game::{GameEntry, GameFile, game_read, game_search};
pub use pack::{pack, pack_to};
pub use test_compose::{StudioTest, test};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
