use gpui::{ClipboardItem, Context, Div, FontWeight, SharedString, div, prelude::*, px};
use launcher_core::remote::{DEFAULT_SERVER_ADDRESS, DEFAULT_SERVER_NAME};
use launcher_core::{ServerStatus, server_overview};

use crate::LauncherApp;
use crate::components::{display, panel, secondary_button, section_label, setting_row};
use crate::theme::{self, color};

pub enum ServerPing {
    NotChecked,
    Checking,
    Online(ServerStatus),
    Offline(SharedString),
}

pub struct ServerInfo {
    pub name: SharedString,
    pub address: SharedString,
    pub ping: ServerPing,
}

impl Default for ServerInfo {
    fn default() -> Self {
        Self {
            name: DEFAULT_SERVER_NAME.into(),
            address: DEFAULT_SERVER_ADDRESS.into(),
            ping: ServerPing::NotChecked,
        }
    }
}

fn status_dot(hex: u32) -> Div {
    div().size(px(10.0)).rounded_full().bg(color(hex))
}

fn value(text: impl Into<SharedString>) -> Div {
    div()
        .text_color(color(theme::TEXT_MUTED))
        .truncate()
        .child(text.into())
}

impl LauncherApp {
    pub fn refresh_server(&mut self, cx: &mut Context<Self>) {
        if matches!(self.server.ping, ServerPing::Checking) {
            return;
        }
        self.server.ping = ServerPing::Checking;
        let task = cx
            .background_executor()
            .spawn(async move { server_overview() });
        cx.spawn(async move |this, cx| {
            let overview = task.await;
            this.update(cx, |this, cx| {
                this.server.name = overview.name.into();
                this.server.address = overview.address.into();
                this.server.ping = match overview.status {
                    Ok(status) => ServerPing::Online(status),
                    Err(error) => ServerPing::Offline(error.into()),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn server_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (dot, label) = match &self.server.ping {
            ServerPing::NotChecked | ServerPing::Checking => (theme::TEXT_DIM, "Verificando..."),
            ServerPing::Online(_) => (theme::SUCCESS, "Online"),
            ServerPing::Offline(_) => (theme::ACCENT, "Offline"),
        };

        let address = self.server.address.clone();
        let details = match &self.server.ping {
            ServerPing::Online(status) => div()
                .flex()
                .flex_col()
                .child(setting_row("Jogadores").child(value(format!(
                    "{} / {}",
                    status.players_online, status.players_max
                ))))
                .child(setting_row("Versão").child(value(status.version.clone())))
                .child(setting_row("Ping").child(value(format!("{} ms", status.latency_ms))))
                .when(!status.motd.is_empty(), |details| {
                    details.child(setting_row("Mensagem").child(value(status.motd.clone())))
                }),
            ServerPing::Offline(error) => div()
                .flex()
                .flex_col()
                .child(setting_row("Detalhe").child(value(error.clone()))),
            _ => div(),
        };

        div()
            .id("server-tab")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_4()
            .p_6()
            .overflow_y_scroll()
            .child(
                panel()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(display(self.server.name.clone()).text_size(px(28.0)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .font_weight(FontWeight::BOLD)
                                    .child(status_dot(dot))
                                    .child(label),
                            ),
                    )
                    .child(
                        setting_row("Endereço").child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .justify_end()
                                .gap_3()
                                .child(value(address.clone()))
                                .child(secondary_button("copy-address", "Copiar").on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            address.to_string(),
                                        ));
                                        this.status = "Endereço copiado.".into();
                                        cx.notify();
                                    }),
                                )),
                        ),
                    ),
            )
            .child(panel().child(section_label("Status")).child(details).child(
                div().flex().justify_end().child(
                    secondary_button("refresh-server", "Atualizar").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.refresh_server(cx);
                            cx.notify();
                        },
                    )),
                ),
            ))
    }
}
