//! The status bar at the bottom of a project window, with the item of rust-analyzer and its popup: section 3,
//! "States", of `docs/specs/language-server.md`. A project without Rust shows no item, and then no status bar.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::{Popover, PopoverState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::{
    Icon, IconName, Sizable as _, StyledExt as _, Theme, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use verstack_language::{Health, LanguageService as _, State};
use verstack_lsp::Server;

use crate::services::{Rust, Services, ShowLog, StateNote, Trust, install_action, missing_text};

/// What the item shows, and what its popup offers.
struct Item {
    /// `None`: the icon only.
    label: Option<String>,
    /// The state in words, for the popup.
    summary: String,
    tone: Tone,
    percent: Option<u8>,
    acts: Vec<Act>,
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Normal,
    Warning,
    Error,
}

#[derive(Clone, Copy)]
enum Act {
    Trust(Trust),
    Server(&'static str, fn(&Server)),
    ShowLog,
}

const START: Act = Act::Server("Start", |server| server.start());
const RESTART: Act = Act::Server("Restart", |server| server.restart());
const STOP: Act = Act::Server("Stop", |server| server.stop());

pub fn render(services: &Entity<Services>, cx: &App) -> Option<StatusBar> {
    let item = item(services.read(cx).rust())?;
    let color = color(item.tone, cx);
    let mut trigger = Button::new("rust-analyzer")
        .ghost()
        .xsmall()
        .icon(Icon::new(IconName::Cpu).text_color(color));
    if let Some(label) = item.label {
        trigger = trigger.label(label).text_color(color);
    }
    let progress = item.percent.map(|percent| {
        Progress::new("rust-analyzer-progress")
            .value(f32::from(percent))
            .w(px(80.))
    });
    let services = services.clone();
    let popover = Popover::new("rust-analyzer-popup")
        .anchor(Anchor::BottomRight)
        .trigger(trigger)
        .on_open_change(|open, window, cx| {
            if *open {
                window.remove_notification::<StateNote>(cx);
            }
        })
        .content(move |_, _, cx| popup(&services, cx));
    Some(
        StatusBar::new().right(
            h_flex()
                .gap_2()
                .items_center()
                .children(progress)
                .child(popover),
        ),
    )
}

fn popup(services: &Entity<Services>, cx: &mut Context<PopoverState>) -> AnyElement {
    let Some(item) = item(services.read(cx).rust()) else {
        return div().into_any_element();
    };
    let popover = cx.entity();
    let parent = services.read(cx).root().parent().map(|parent| {
        let name = parent.file_name().unwrap_or(parent.as_os_str());
        format!("Trust All in “{}”…", name.to_string_lossy())
    });
    let acts = item.acts.iter().filter_map(|&act| {
        let label: SharedString = match act {
            Act::Trust(Trust::Project) => "Trust Project…".into(),
            Act::Trust(Trust::Parent) => parent.clone()?.into(),
            Act::Server(label, _) => label.into(),
            Act::ShowLog => "Show Log".into(),
        };
        Some((act, label))
    });
    let buttons = acts.enumerate().map(|(ix, (act, label))| {
        let (services, popover) = (services.clone(), popover.clone());
        Button::new(("act", ix))
            .label(label)
            .small()
            .when(ix == 0, |button| button.primary())
            .on_click(move |_, window, cx| {
                popover.update(cx, |popover, cx| popover.dismiss(window, cx));
                match act {
                    Act::Trust(trust) => {
                        services.update(cx, |services, cx| services.ask(trust, cx))
                    }
                    Act::Server(_, act) => {
                        if let Some(server) = services.read(cx).server() {
                            act(server);
                        }
                    }
                    Act::ShowLog => window.dispatch_action(Box::new(ShowLog), cx),
                }
            })
    });
    v_flex()
        .gap_2()
        .w(px(320.))
        .child(div().text_sm().font_semibold().child("rust-analyzer"))
        .child(
            div()
                .text_sm()
                .text_color(color(item.tone, cx))
                .child(item.summary),
        )
        .child(h_flex().gap_2().flex_wrap().children(buttons))
        .into_any_element()
}

fn color(tone: Tone, cx: &App) -> Hsla {
    let theme = Theme::global(cx);
    match tone {
        Tone::Normal => theme.muted_foreground,
        Tone::Warning => theme.warning,
        Tone::Error => theme.danger,
    }
}

fn item(rust: &Rust) -> Option<Item> {
    let item = |label: &str, summary: String, tone, acts: &[Act]| Item {
        label: Some(format!("rust-analyzer: {label}")),
        summary,
        tone,
        percent: None,
        acts: acts.to_vec(),
    };
    let status = match rust {
        Rust::None => return None,
        Rust::SafeMode => {
            let summary = "The project is not trusted, so rust-analyzer does not run.".into();
            return Some(item(
                "Safe Mode",
                summary,
                Tone::Normal,
                &[Act::Trust(Trust::Project), Act::Trust(Trust::Parent)],
            ));
        }
        Rust::Starting => return Some(item("starting…", "Starting.".into(), Tone::Normal, &[])),
        Rust::Running { status, .. } => status,
    };
    let progress = status
        .progress
        .as_ref()
        .filter(|_| matches!(status.state, State::Loading | State::Ready(_)));
    let mut item = match &status.state {
        State::NotInstalled(missing) => {
            let act = install_action(missing);
            item(
                "not installed",
                missing_text(missing),
                Tone::Warning,
                &[Act::Server(act.0, act.1)],
            )
        }
        State::Installing => {
            let line = status.message.as_deref().unwrap_or("rustup installs it.");
            let summary = format!("{line}\nVerstack can be closed: the install continues.");
            item("installing…", summary, Tone::Normal, &[Act::ShowLog])
        }
        State::Starting => item(
            "starting…",
            "Starting.".into(),
            Tone::Normal,
            &[STOP, Act::ShowLog],
        ),
        State::Loading => item(
            "loading…",
            "Loading the project.".into(),
            Tone::Normal,
            &[STOP, Act::ShowLog],
        ),
        State::Ready(health) => {
            let (tone, summary) = match health {
                Health::Ok => (Tone::Normal, "Ready."),
                Health::Warning => (Tone::Warning, "Ready, with a warning."),
                Health::Error => (Tone::Error, "Ready, with an error."),
            };
            let summary = status.message.clone().unwrap_or_else(|| summary.into());
            Item {
                label: None,
                ..item("", summary, tone, &[RESTART, STOP, Act::ShowLog])
            }
        }
        State::NotResponding => item(
            "not responding",
            "It does not answer. A large project can keep it busy.".into(),
            Tone::Warning,
            &[RESTART, Act::ShowLog],
        ),
        State::Failed { reason } => item(
            "failed",
            reason.clone(),
            Tone::Error,
            &[RESTART, Act::ShowLog],
        ),
        State::Stopped => item("stopped", "Stopped.".into(), Tone::Normal, &[START]),
    };
    if let Some(progress) = progress {
        let text = match &progress.message {
            Some(message) => format!("{} {message}", progress.title),
            None => progress.title.clone(),
        };
        item.label = Some(format!("rust-analyzer: {text}"));
        item.summary = text;
        item.percent = progress.percent;
    }
    Some(item)
}
