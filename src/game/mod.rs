use tracing::info;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomState {
    WaitingForPlayers,
    Countdown { seconds_left: u32 },
    InGame { elapsed_ticks: u64 },
    Ending,
}

pub trait Minigame: Send + Sync {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn min_players(&self) -> usize;
    fn max_players(&self) -> usize;
    fn on_tick(&mut self, state: &mut RoomState);
}

pub struct SkyRushMinigame;

impl Minigame for SkyRushMinigame {
    fn id(&self) -> &'static str {
        "skyrush"
    }

    fn display_name(&self) -> &'static str {
        "Zelria SkyRush"
    }

    fn min_players(&self) -> usize {
        2
    }

    fn max_players(&self) -> usize {
        16
    }

    fn on_tick(&mut self, _state: &mut RoomState) {}
}

pub struct MinigameManager {
    games: Vec<Box<dyn Minigame>>,
}

impl MinigameManager {
    pub fn new() -> Self {
        let mut manager = Self { games: Vec::new() };
        manager.register(Box::new(SkyRushMinigame));
        manager
    }

    pub fn register(&mut self, game: Box<dyn Minigame>) {
        info!(
            "[MinigameEngine] Registered minigame '{}' ({}) [players: {}..={}]",
            game.display_name(),
            game.id(),
            game.min_players(),
            game.max_players()
        );
        self.games.push(game);
    }
}
