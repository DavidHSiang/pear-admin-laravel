mod inspire;
mod pear_admin;

pub(crate) use pear_admin::register as pear_commands;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("inspire").hourly();
}
