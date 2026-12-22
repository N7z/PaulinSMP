#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod components;
mod mods_page;
mod server_tab;
mod settings_page;
mod theme;

use components::{
    bottom_bar, brand, display, nav_tab, panel, play_button, primary_button, secondary_button,
    section_label, selectable_card, sub_tab, sub_tab_bar, top_bar,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{
    App, Bounds, Context, FontWeight, PathPromptOptions, SharedString, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, relative, size,
};
use gpui_platform::application;
use launcher_core::{
    Config, DetectedLauncher, GameWatcher, LauncherKind, Prepared, Progress, detect_all,
    from_manual_path, game_dir_for, launch, prepare,
};
use mods_page::{ModFilter, ModsState};
use server_tab::{ServerInfo, ServerPing};
use theme::color;

const WATCH_INTERVAL: Duration = Duration::from_secs(2);
const OPENING_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlayTab {
    Launchers,
    Server,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Play,
    Mods,
    Settings,
}

struct LauncherApp {
    page: Page,
    play_tab: PlayTab,
    server: ServerInfo,
    mods: ModsState,
    mod_filter: ModFilter,
    found: Vec<DetectedLauncher>,
    config: Config,
    status: SharedString,
    busy: bool,
    progress: Option<f32>,
    game_running: bool,
    opening_since: Option<Instant>,
}

impl LauncherApp {
    fn new() -> Self {
        let mut app = Self {
            page: Page::Play,
            play_tab: PlayTab::Launchers,
            server: ServerInfo::default(),
            mods: ModsState::Idle,
            mod_filter: ModFilter::Mods,
            found: Vec::new(),
            config: Config::load(),
            status: "".into(),
            busy: false,
            progress: None,
            game_running: false,
            opening_since: None,
        };
        app.rescan();
        app
    }

    fn rescan(&mut self) {
        self.found = detect_all();

        if let Some(selected) = self.config.selected.clone() {
            let repaired = selected.clone().repaired();
            if repaired.as_ref() != Some(&selected) {
                self.config.selected = repaired;
                self.save();
            }
        }

        if let Some(selected) = &self.config.selected {
            if !selected.still_exists() {
                self.config.selected = None;
                self.save();
            } else if !self.found.contains(selected) {
                self.found.push(selected.clone());
            }
        }

        if self.config.selected.is_none() && self.found.len() == 1 {
            self.select(self.found[0].clone());
        }

        self.status = match self.found.len() {
            0 => "Nenhum launcher encontrado. Use \"Escolher manualmente\".".into(),
            1 => "1 launcher encontrado.".into(),
            n => format!("{n} launchers encontrados.").into(),
        };
    }

    fn select(&mut self, launcher: DetectedLauncher) {
        self.config.selected = Some(launcher);
        self.save();
    }

    fn save(&mut self) {
        if let Err(error) = self.config.save() {
            self.status = format!("Não deu pra salvar a config: {error}").into();
        }
    }

    fn is_opening(&self) -> bool {
        self.opening_since
            .is_some_and(|since| since.elapsed() < OPENING_TIMEOUT)
    }

    fn watch_game(&self, cx: &mut Context<Self>) {
        let watcher = Arc::new(Mutex::new(GameWatcher::new()));
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(WATCH_INTERVAL).await;
                let Ok(game_dir) = this.update(cx, |this, _| {
                    this.config.selected.as_ref().map(game_dir_for)
                }) else {
                    break;
                };
                let running = match game_dir {
                    Some(game_dir) => {
                        let watcher = watcher.clone();
                        cx.background_executor()
                            .spawn(async move {
                                watcher
                                    .lock()
                                    .map(|mut watcher| watcher.is_running(&game_dir))
                                    .unwrap_or(false)
                            })
                            .await
                    }
                    None => false,
                };
                if this
                    .update(cx, |this, cx| this.set_game_running(running, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn set_game_running(&mut self, running: bool, cx: &mut Context<Self>) {
        if running || !self.is_opening() {
            self.opening_since = None;
        }
        if running != self.game_running {
            self.game_running = running;
            self.status = if running {
                "Bom jogo!".into()
            } else {
                "O jogo foi fechado.".into()
            };
        }
        cx.notify();
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.game_running {
            return;
        }
        self.opening_since = None;
        let Some(launcher) = self.config.selected.clone() else {
            self.status = "Escolha um launcher primeiro.".into();
            return;
        };
        self.busy = true;
        self.progress = None;
        self.status = "Preparando...".into();

        let (sender, mut receiver) = mpsc::unbounded::<Progress>();
        let worker_launcher = launcher.clone();
        let memory = self.config.memory_mb;
        let task = cx.background_executor().spawn(async move {
            let sender = Mutex::new(sender);
            prepare(&worker_launcher, memory, &|progress| {
                if let Ok(sender) = sender.lock() {
                    let _ = sender.unbounded_send(progress);
                }
            })
        });

        cx.spawn(async move |this, cx| {
            while let Some(progress) = receiver.next().await {
                this.update(cx, |this, cx| {
                    this.apply_progress(progress);
                    cx.notify();
                })
                .ok();
            }
            let result = task.await;
            this.update(cx, |this, cx| {
                this.finish(&launcher, result, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply_progress(&mut self, progress: Progress) {
        match progress {
            Progress::Step(text) => {
                self.status = text.into();
                self.progress = None;
            }
            Progress::Reading { done, total } => {
                self.status = format!("Conferindo o modpack ({done}/{total})...").into();
                self.progress = Some(done as f32 / total.max(1) as f32);
            }
            Progress::Downloading { done, total, name } => {
                self.status = format!("Baixando {done}/{total}: {name}").into();
                self.progress = Some(done as f32 / total.max(1) as f32);
            }
        }
    }

    fn finish(
        &mut self,
        launcher: &DetectedLauncher,
        result: anyhow::Result<Prepared>,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        self.progress = None;
        let prepared = match result {
            Ok(prepared) => prepared,
            Err(error) => {
                self.status = format!("Erro: {error:#}").into();
                return;
            }
        };
        let address = prepared.remote.server_address.as_str();
        let launched = launch(launcher, Some(address));
        if launched.is_ok() && self.config.close_on_play {
            cx.quit();
            return;
        }
        if launched.is_ok() {
            self.opening_since = Some(Instant::now());
        }
        self.status = match launched {
            Ok(()) => match launcher.kind {
                LauncherKind::Prism => {
                    format!("Tudo certo! Abrindo o Prism e entrando em {address}...").into()
                }
                LauncherKind::Official => {
                    "Tudo certo! Escolha o perfil PaulinSMP no launcher e clique em Jogar.".into()
                }
                LauncherKind::SkLauncher => {
                    "Tudo certo! Escolha a instalação PaulinSMP no SKlauncher e clique em Jogar."
                        .into()
                }
                LauncherKind::SkLauncher4 => {
                    "Tudo certo! O SKlauncher vai abrir o jogo sozinho. Se for sua primeira vez nele, faça login e clique em Jogar de novo."
                        .into()
                }
            },
            Err(error) => format!("Mods prontos, mas não deu pra abrir o launcher: {error}").into(),
        };
    }

    fn pick_manually(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Escolher launcher".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(exe) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| {
                let launcher = match from_manual_path(exe) {
                    Ok(launcher) => launcher,
                    Err(message) => {
                        this.status = message.into();
                        cx.notify();
                        return;
                    }
                };
                if !this.found.contains(&launcher) {
                    this.found.push(launcher.clone());
                }
                this.status = format!("{} adicionado.", launcher.kind.label()).into();
                this.select(launcher);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl LauncherApp {
    fn launcher_cards(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.found.is_empty() {
            return panel()
                .items_center()
                .py_10()
                .child(display("Nenhum launcher").text_size(px(26.0)))
                .child(div().text_sm().text_color(color(theme::TEXT_MUTED)).child(
                    "Instale o Minecraft Launcher, o Prism ou o SKlauncher, ou escolha o executável manualmente.",
                ))
                .child(
                    primary_button("empty-manual", "Escolher executável")
                        .mt_2()
                        .on_click(cx.listener(|this, _, _, cx| this.pick_manually(cx))),
                )
                .into_any_element();
        }
        let selected = self.config.selected.clone();
        let cards = self.found.iter().enumerate().map(|(index, launcher)| {
            let item = launcher.clone();
            selectable_card(
                ("launcher", index),
                launcher.kind.label(),
                launcher.target.describe(),
                selected.as_ref() == Some(launcher),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select(item.clone());
                cx.notify();
            }))
        });
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .children(cards)
            .into_any_element()
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |id: &'static str, label: &'static str, page: Page| {
            nav_tab(id, label, self.page == page).on_click(cx.listener(move |this, _, _, cx| {
                this.open_page(page, cx);
                cx.notify();
            }))
        };
        top_bar().child(brand("PaulinSMP")).child(
            div()
                .flex()
                .gap_2()
                .child(tab("tab-play", "Jogar", Page::Play))
                .child(tab("tab-mods", "Mods", Page::Mods))
                .child(tab("tab-settings", "Configurações", Page::Settings)),
        )
    }

    fn open_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        if page == Page::Mods && matches!(self.mods, ModsState::Idle) {
            self.load_mods(cx);
        }
    }

    fn open_play_tab(&mut self, tab: PlayTab, cx: &mut Context<Self>) {
        self.play_tab = tab;
        if tab == PlayTab::Server && matches!(self.server.ping, ServerPing::NotChecked) {
            self.refresh_server(cx);
        }
    }

    fn play_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |id: &'static str, label: &'static str, target: PlayTab| {
            sub_tab(id, label, self.play_tab == target).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.open_play_tab(target, cx);
                    cx.notify();
                },
            ))
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                sub_tab_bar()
                    .child(tab("sub-launchers", "Launchers", PlayTab::Launchers))
                    .child(tab("sub-server", "Servidor", PlayTab::Server)),
            )
            .child(match self.play_tab {
                PlayTab::Launchers => self.launchers_tab(cx).into_any_element(),
                PlayTab::Server => self.server_tab(cx).into_any_element(),
            })
    }

    fn launchers_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().flex_1().min_h_0().child(
            div()
                .flex()
                .flex_1()
                .gap_6()
                .p_6()
                .min_h_0()
                .child(
                    div()
                        .id("launcher-list")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap_4()
                        .overflow_y_scroll()
                        .child(
                            div().flex().flex_col().gap_1().child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::BOLD)
                                    .child("Escolha seu launcher"),
                            ),
                        )
                        .child(self.launcher_cards(cx)),
                )
                .child(self.side_panel(cx)),
        )
    }

    fn side_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = match &self.config.selected {
            Some(launcher) => div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child(launcher.kind.label()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(color(theme::TEXT_MUTED))
                        .child(launcher.target.describe()),
                ),
            None => div()
                .text_sm()
                .text_color(color(theme::TEXT_MUTED))
                .child("Nenhum launcher escolhido ainda."),
        };

        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_4()
            .w(theme::SIDE_PANEL_WIDTH)
            .child(
                panel()
                    .child(section_label("Launcher atual"))
                    .child(current),
            )
            .child(
                panel()
                    .child(section_label("Não achou o seu?"))
                    .child(
                        secondary_button("rescan", "Procurar de novo").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.rescan();
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        secondary_button("manual", "Escolher manualmente")
                            .on_click(cx.listener(|this, _, _, cx| this.pick_manually(cx))),
                    ),
            )
    }
}

impl Render for LauncherApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.config.selected.is_some();
        let (play_label, play_enabled) = if self.busy {
            ("Aguarde", false)
        } else if self.game_running {
            ("Jogando", false)
        } else if self.is_opening() {
            ("Abrindo", true)
        } else {
            ("Jogar", true)
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(color(theme::BG))
            .font_family(theme::FONT_FAMILY)
            .text_color(color(theme::TEXT))
            .child(self.header(cx))
            .child(match self.page {
                Page::Play => self.play_page(cx).into_any_element(),
                Page::Mods => self.mods_page(cx).into_any_element(),
                Page::Settings => self.settings_page(cx).into_any_element(),
            })
            .child(
                div()
                    .h(px(3.0))
                    .w_full()
                    .flex_none()
                    .bg(color(theme::BAR))
                    .when_some(self.progress, |bar, fraction| {
                        bar.child(
                            div()
                                .h_full()
                                .w(relative(fraction.clamp(0.0, 1.0)))
                                .bg(color(theme::ACCENT)),
                        )
                    }),
            )
            .child(
                bottom_bar()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .px_3()
                            .py_2()
                            .rounded(theme::RADIUS)
                            .bg(color(theme::SURFACE))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(theme::TEXT_MUTED))
                                    .child("PaulinSMP Launcher"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_lg().font_weight(FontWeight::BOLD).child(
                                if self.game_running {
                                    "Jogando"
                                } else if ready {
                                    "Pronto para jogar"
                                } else {
                                    "Escolha um launcher"
                                },
                            ))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(color(theme::TEXT_MUTED))
                                    .truncate()
                                    .child(self.status.clone()),
                            ),
                    )
                    .child(
                        play_button("play", play_label, play_enabled).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.play(cx);
                                cx.notify();
                            },
                        )),
                    ),
            )
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    application().run(|cx: &mut App| {
        theme::load_fonts(cx);
        if cx.compositor_name() == "headless" {
            log::error!(
                "sem servidor de janelas: o GPUI está em modo headless e nada vai aparecer"
            );
        }
        let bounds = Bounds::centered(None, size(px(980.0), px(640.0)), cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(820.0), px(520.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("PaulinSMP Launcher".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx| {
                    let app = LauncherApp::new();
                    app.watch_game(cx);
                    app
                })
            },
        );
        cx.spawn(async move |_| {
            if let Err(error) = window.await {
                log::error!("falha ao abrir a janela: {error:#}");
            }
        })
        .detach();
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
