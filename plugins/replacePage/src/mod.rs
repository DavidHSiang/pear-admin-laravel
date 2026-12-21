use crate::plugins::Hooks;

pub const HOOKS: Hooks = Hooks {
    homepage: Some("replacePage_index"),
    ..Hooks::EMPTY
};
