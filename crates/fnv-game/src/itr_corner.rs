//! ITR's corner messages (docs/spec-notes/ext-itr.md §6a): the event a mod draws them from,
//! and the settings by which one takes over their sounds and turns the objectives' lines and
//! the reputations' boxes into messages. ELMO, a message list for the HUD, is made of both.

use crate::game::Game;
use fnv_script::vm::XVal;

const EVENT: &str = "ITR:OnCornerMessage";
/// ITR's own settings, read in a session that plays a mod manager's list, as the other
/// extenders' (`crate::stewie_inis::use_base_ini`).
const BASE_INI: &str = "config\\itr-nvse.ini";
/// A mod's settings for ITR, one file each [observed: ELMO's `config\itr\ELMO.ini`].
const MOD_INIS: &str = "config\\itr";

/// What a corner message is about, as the event's last argument tells it [observed: ELMO's
/// handler].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CornerKind {
    #[default]
    Plain,
    Objective,
    ObjectiveDone,
    Reputation,
}

/// A corner message as the event's handlers get it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CornerMessage {
    pub text: String,
    /// The icon's file under the textures folder.
    pub icon: String,
    /// The editor ID of the sound that goes with it; empty for none.
    pub sound: String,
    pub seconds: f64,
    pub kind: CornerKind,
}

/// What the INI files ask, any of them being enough [observed: the comments in ITR's and
/// ELMO's files].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CornerSettings {
    /// The messages' sounds are the mod's to play.
    pub sounds_by_mod: bool,
    /// Objectives come as corner messages, not as the quest lines.
    pub objectives: bool,
    /// A reputation's new title comes as a corner message, not in its box.
    pub reputations: bool,
}

#[derive(Debug, Default)]
pub struct ItrCorner {
    settings: Option<CornerSettings>,
    pending: Vec<CornerMessage>,
}

impl Game<'_> {
    /// The settings, read from the files at the first asking.
    pub fn corner_settings(&mut self) -> CornerSettings {
        if let Some(s) = self.hud.itr_corner.settings {
            return s;
        }
        let mut s = CornerSettings::default();
        let mut add = |text: &str, section: &str| {
            let mut ini = crate::stewie_inis::StewieIniMap::default();
            ini.parse_into(text);
            let on = |key: &str| ini.get_bool(section, key).unwrap_or(false);
            s.sounds_by_mod |= on("bSuppressSound");
            s.objectives |= on("bSuppressObjectives");
            s.reputations |= on("bSuppressReputation");
        };
        if let Some(text) = crate::stewie_inis::plays_a_mod_list().then(|| self.mod_files.read_text_any_case(BASE_INI)).flatten() {
            add(&text, "Tweaks");
        }
        for (_, text) in self.mod_files.read_folder_inis(MOD_INIS) {
            add(&text, "CornerMessage");
        }
        self.hud.itr_corner.settings = Some(s);
        s
    }

    /// The engine put a message in the corner: the event's handlers get it on the next frame,
    /// as ShowOff's do (`Game::corner_handlers_run`).
    pub fn itr_corner_message(&mut self, message: CornerMessage) {
        if self.handled("itr:oncornermessage") {
            self.hud.itr_corner.pending.push(message);
        }
    }

    /// ITR:OnCornerMessage for the messages since the last frame: the text, the icon's type
    /// (0, as ShowOff's handlers get it), its file, the sound's editor ID, the seconds, and
    /// what it is about [observed: ELMO's handler takes these six].
    pub(crate) fn itr_corner_run(&mut self) {
        for m in std::mem::take(&mut self.hud.itr_corner.pending) {
            self.dispatch_event(EVENT, vec![XVal::Str(m.text), XVal::Num(0.0), XVal::Str(m.icon), XVal::Str(m.sound), XVal::Num(m.seconds), XVal::Num(m.kind as i32 as f64)], None);
        }
    }
}
