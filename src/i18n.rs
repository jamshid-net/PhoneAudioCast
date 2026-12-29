//! User-visible texts in Uzbek, Russian and English. The log stays English.
//!
//! The language is stored in the registry (not in the config) because the
//! installer, which asks for it, writes it there too.

use std::sync::atomic::{AtomicU8, Ordering};

use tracing::{info, warn};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows_registry::CURRENT_USER;

use crate::audio_out::Stream;
use crate::engine::{Notice, Status};
use crate::radio::RadioStatus;

const KEY: &str = r"Software\PhoneAudioCast";
const VALUE: &str = "Language";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Uz,
    Ru,
    En,
}

static CURRENT: AtomicU8 = AtomicU8::new(Lang::En as u8);

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Uz, Lang::Ru, Lang::En];

    pub fn code(self) -> &'static str {
        match self {
            Lang::Uz => "uz",
            Lang::Ru => "ru",
            Lang::En => "en",
        }
    }

    /// The language's own name, for the language menu.
    pub fn name(self) -> &'static str {
        match self {
            Lang::Uz => "O'zbekcha",
            Lang::Ru => "Русский",
            Lang::En => "English",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.code() == code)
    }

    /// The low 10 bits of a Windows LANGID are the primary language.
    fn from_langid(langid: u16) -> Self {
        match langid & 0x3FF {
            0x43 => Lang::Uz,
            0x19 => Lang::Ru,
            _ => Lang::En,
        }
    }

    pub fn current() -> Self {
        Self::ALL.into_iter().find(|l| *l as u8 == CURRENT.load(Ordering::Relaxed)).unwrap_or(Lang::En)
    }
}

/// Chosen in the installer or the menu; otherwise the language of Windows.
pub fn init() {
    let chosen = CURRENT_USER.open(KEY).and_then(|k| k.get_string(VALUE)).ok();
    let lang = chosen
        .and_then(|code| Lang::from_code(&code))
        .unwrap_or_else(|| Lang::from_langid(unsafe { GetUserDefaultUILanguage() }));
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn set(lang: Lang) {
    info!(lang = lang.code(), "language changed");
    CURRENT.store(lang as u8, Ordering::Relaxed);
    if let Err(e) = CURRENT_USER.create(KEY).and_then(|k| k.set_string(VALUE, lang.code())) {
        warn!("saving the language failed: {e}");
    }
}

/// Every text has to be given in all languages, or this does not compile.
pub struct Texts {
    pub connect_now: &'static str,
    pub reconnect_now: &'static str,
    pub auto_open: &'static str,
    pub notifications: &'static str,
    pub autostart: &'static str,
    pub language: &'static str,
    pub bluetooth_settings: &'static str,
    pub volume_mixer: &'static str,
    pub open_log: &'static str,
    pub quit: &'static str,
    pub no_phone: &'static str,
    pub service_error: &'static str,
    pub bluetooth: &'static str,
    pub output: &'static str,
    pub audio: &'static str,
    pub muted: &'static str,
    pub no_output: &'static str,
    pub already_running: &'static str,
    pub autostart_failed: &'static str,
    pub cannot_start: &'static str,
    pub unsupported: &'static str,
    disconnected: &'static str,
    waiting: &'static str,
    connected: &'static str,
    radio_unknown: &'static str,
    radio_none: &'static str,
    radio_off: &'static str,
    radio_on: &'static str,
    playing: &'static str,
    silent: &'static str,
    phone_muted: &'static str,
    idle: &'static str,
    notice_connected: &'static str,
    notice_disconnected: &'static str,
    notice_pair_title: &'static str,
    notice_pair: &'static str,
    notice_no_sound: &'static str,
    /// `{}` is the name of the output.
    notice_output_muted: &'static str,
    notice_no_output: &'static str,
}

static UZ: Texts = Texts {
    connect_now: "Hozir ulash",
    reconnect_now: "Qayta ulash",
    auto_open: "Avtomatik ulanish",
    notifications: "Bildirishnomalarni ko'rsatish",
    autostart: "Windows bilan birga ishga tushirish",
    language: "Til",
    bluetooth_settings: "Bluetooth sozlamalari",
    volume_mixer: "Ovoz mikseri",
    open_log: "Jurnalni ochish",
    quit: "Chiqish",
    no_phone: "Juftlangan telefon topilmadi",
    service_error: "Windows'da Bluetooth audio qabul qilish mavjud emas",
    bluetooth: "Bluetooth",
    output: "Chiqish",
    audio: "Ovoz",
    muted: "ovozi o'chirilgan",
    no_output: "yo'q",
    already_running: "Ilova allaqachon ishlayapti. Soat yonidagi shu belgidan foydalaning.",
    autostart_failed: "Avtomatik ishga tushirishni o'zgartirib bo'lmadi. Jurnalga qarang.",
    cannot_start: "PhoneAudioCast ishga tushmadi:",
    unsupported: "Bu Windows versiyasi telefondan Bluetooth orqali ovoz qabul qila olmaydi.\n\nWindows 10 (2004) yoki undan yangi versiya kerak. Windows \"N\" nashrida Media Feature Pack'ni ham o'rnating.",
    disconnected: "Uzilgan",
    waiting: "Kutilmoqda",
    connected: "Ulangan",
    radio_unknown: "holati noma'lum",
    radio_none: "adapter topilmadi",
    radio_off: "o'chiq",
    radio_on: "yoniq",
    playing: "eshitilyapti",
    silent: "jim yoki pauzada",
    phone_muted: "telefon ovozi mikserda o'chirilgan",
    idle: "telefon ovoz yubormayapti",
    notice_connected: "Ulandi. Telefon ovozi shu kompyuterdan chiqadi.",
    notice_disconnected: "Uzildi.",
    notice_pair_title: "Telefonni juftlang",
    notice_pair: "Shu yerni bosing va Bluetooth sozlamalarida telefoningizni qo'shing. Keyin u o'zi ulanadi.",
    notice_no_sound: "Ovoz yo'qmi?",
    notice_output_muted: "Telefon ulangan, lekin \"{}\" ovozi o'chirilgan yoki nolga tushirilgan.",
    notice_no_output: "Telefon ulangan, lekin kompyuterda ovoz chiqarish qurilmasi yo'q.",
};

static RU: Texts = Texts {
    connect_now: "Подключить сейчас",
    reconnect_now: "Переподключить",
    auto_open: "Подключаться автоматически",
    notifications: "Показывать уведомления",
    autostart: "Запускать вместе с Windows",
    language: "Язык",
    bluetooth_settings: "Параметры Bluetooth",
    volume_mixer: "Микшер громкости",
    open_log: "Открыть журнал",
    quit: "Выход",
    no_phone: "Сопряжённый телефон не найден",
    service_error: "Приём звука по Bluetooth в Windows недоступен",
    bluetooth: "Bluetooth",
    output: "Вывод",
    audio: "Звук",
    muted: "звук выключен",
    no_output: "нет",
    already_running: "Программа уже запущена. Используйте этот значок возле часов.",
    autostart_failed: "Не удалось изменить автозапуск. Подробности в журнале.",
    cannot_start: "Не удалось запустить PhoneAudioCast:",
    unsupported: "Эта версия Windows не умеет принимать звук с телефона по Bluetooth.\n\nНужна Windows 10 (2004) или новее. В выпуске Windows \"N\" установите также Media Feature Pack.",
    disconnected: "Отключён",
    waiting: "Ожидание",
    connected: "Подключён",
    radio_unknown: "состояние неизвестно",
    radio_none: "адаптер не найден",
    radio_off: "выключен",
    radio_on: "включён",
    playing: "воспроизводится",
    silent: "тишина или пауза",
    phone_muted: "телефон отключён в микшере",
    idle: "телефон не передаёт звук",
    notice_connected: "Подключён. Звук телефона идёт через этот компьютер.",
    notice_disconnected: "Отключён.",
    notice_pair_title: "Подключите телефон",
    notice_pair: "Нажмите здесь и добавьте телефон в параметрах Bluetooth. Дальше он подключится сам.",
    notice_no_sound: "Нет звука?",
    notice_output_muted: "Телефон подключён, но у \"{}\" выключен звук или громкость на нуле.",
    notice_no_output: "Телефон подключён, но на компьютере нет устройства вывода звука.",
};

static EN: Texts = Texts {
    connect_now: "Connect now",
    reconnect_now: "Reconnect now",
    auto_open: "Connect automatically",
    notifications: "Show notifications",
    autostart: "Start with Windows",
    language: "Language",
    bluetooth_settings: "Bluetooth settings",
    volume_mixer: "Volume mixer",
    open_log: "Open log",
    quit: "Quit",
    no_phone: "No paired phone found",
    service_error: "Receiving Bluetooth audio is unavailable in this Windows",
    bluetooth: "Bluetooth",
    output: "Output",
    audio: "Audio",
    muted: "muted",
    no_output: "none",
    already_running: "Already running. Use this icon next to the clock.",
    autostart_failed: "Could not change \"Start with Windows\". See the log.",
    cannot_start: "PhoneAudioCast cannot start:",
    unsupported: "This version of Windows cannot receive audio from a phone over Bluetooth.\n\nWindows 10 (2004) or newer is required. On a Windows \"N\" edition also install the Media Feature Pack.",
    disconnected: "Disconnected",
    waiting: "Waiting",
    connected: "Connected",
    radio_unknown: "status unknown",
    radio_none: "no adapter found",
    radio_off: "off",
    radio_on: "on",
    playing: "playing",
    silent: "silent or paused",
    phone_muted: "phone is muted in the Volume mixer",
    idle: "nothing from the phone",
    notice_connected: "Connected. The phone's audio plays on this PC.",
    notice_disconnected: "Disconnected.",
    notice_pair_title: "Pair your phone",
    notice_pair: "Click here and add your phone in the Bluetooth settings. It will connect by itself afterwards.",
    notice_no_sound: "No sound?",
    notice_output_muted: "The phone is connected, but \"{}\" is muted or at zero volume.",
    notice_no_output: "The phone is connected, but this PC has no audio output.",
};

fn texts(lang: Lang) -> &'static Texts {
    match lang {
        Lang::Uz => &UZ,
        Lang::Ru => &RU,
        Lang::En => &EN,
    }
}

/// The texts in the current language.
pub fn t() -> &'static Texts {
    texts(Lang::current())
}

impl Texts {
    pub fn status(&self, status: Status) -> &'static str {
        match status {
            Status::Disconnected => self.disconnected,
            Status::Waiting => self.waiting,
            Status::Connected => self.connected,
        }
    }

    pub fn radio(&self, radio: RadioStatus) -> &'static str {
        match radio {
            RadioStatus::Unknown => self.radio_unknown,
            RadioStatus::NoAdapter => self.radio_none,
            RadioStatus::Off => self.radio_off,
            RadioStatus::On => self.radio_on,
        }
    }

    pub fn stream(&self, stream: Stream) -> &'static str {
        match stream {
            Stream::Playing => self.playing,
            Stream::Silent => self.silent,
            Stream::Muted => self.phone_muted,
            Stream::Idle => self.idle,
        }
    }

    /// Title and body.
    pub fn notice(&self, notice: &Notice) -> (String, String) {
        match notice {
            Notice::Connected(phone) => (phone.clone(), self.notice_connected.into()),
            Notice::Disconnected(phone) => (phone.clone(), self.notice_disconnected.into()),
            Notice::PairPhone => (self.notice_pair_title.into(), self.notice_pair.into()),
            Notice::OutputMuted(output) => {
                (self.notice_no_sound.into(), self.notice_output_muted.replace("{}", output))
            }
            Notice::NoOutput => (self.notice_no_sound.into(), self.notice_no_output.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_language_picks_the_default() {
        assert_eq!(Lang::from_langid(0x0443), Lang::Uz); // Latin
        assert_eq!(Lang::from_langid(0x0843), Lang::Uz); // Cyrillic
        assert_eq!(Lang::from_langid(0x0419), Lang::Ru);
        assert_eq!(Lang::from_langid(0x0409), Lang::En);
        assert_eq!(Lang::from_langid(0x0407), Lang::En); // German: no translation
    }

    #[test]
    fn codes_round_trip_and_bad_codes_are_ignored() {
        for lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
        }
        assert_eq!(Lang::from_code("de"), None);
    }

    #[test]
    fn notices_fit_a_windows_balloon_in_every_language() {
        let long = "Speakers (Some Really Long Device Name Audio)".to_string();
        for lang in Lang::ALL {
            for notice in [
                Notice::Connected("Phone".into()),
                Notice::Disconnected("Phone".into()),
                Notice::PairPhone,
                Notice::OutputMuted(long.clone()),
                Notice::NoOutput,
            ] {
                let (title, body) = texts(lang).notice(&notice);
                assert!(!title.is_empty() && title.encode_utf16().count() < 64, "{lang:?} {title}");
                assert!(!body.is_empty() && body.encode_utf16().count() < 256, "{lang:?} {body}");
                assert!(!body.contains("{}"));
            }
        }
    }
}
