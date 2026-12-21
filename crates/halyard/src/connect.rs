//! Where Halyard is pointed at a server.

use rune::{El, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, TextInput};

use crate::app::{App, Screen};
use crate::icons;
use crate::theme::Theme;

pub fn page(s: &App, t: &Theme) -> El {
    let k = &t.k;
    let field = TextInput::new(&s.connect_text)
        .placeholder("you@server, or a pairing link")
        .label("Server")
        .width(None)
        .invalid(!s.connect_error.is_empty())
        .on_edit(|s: &mut App| &mut s.connect_text)
        .on_submit(|s: &mut App, _: &mut Tx| s.submit_connect())
        .build(k)
        .key("connect-field")
        .autofocus();
    let go = Button::new(if s.connecting { "Connecting…" } else { "Connect" }).variant(ButtonVariant::Contrast).disabled(s.connecting).on_press(|s: &mut App| s.submit_connect()).build(k).key("connect-go");
    let mut c = col()
        .w(440.0)
        .gap(14.0)
        .child(row().gap(10.0).center_y().child(icon(&icons::HALYARD, 30.0).color(t.accent)).child(text("Halyard").font(TextStyle::new(26.0, 650.0)).color(k.c.text_base)))
        .child(text("Connect to a machine that runs T3 Code.").font(t.body()).color(k.c.text_muted))
        .child(row().w_full().gap(8.0).center_y().child(el().grow(1.0).min_w(0.0).child(field)).child(go));
    if !s.connect_error.is_empty() {
        c = c.child(text(s.connect_error.clone()).key("connect-error").role("alert").font(k.ty.text_small).color(k.c.danger.fg).wrap());
    }
    let way = |head: &str, about: &str| col().gap(2.0).child(text(head.to_owned()).font(k.ty.text_small_medium).color(k.c.text_base)).child(text(about.to_owned()).font(k.ty.text_small).color(k.c.text_muted).wrap());
    c = c
        .child(way("Over SSH", "Type the host as you would after “ssh”. Your keys and SSH config are used, and nothing is opened to the network."))
        .child(way("With a pairing link", "Run “t3 pair” on the server and paste the link it prints."));
    if !s.config.servers.is_empty() {
        c = c.child(el().h(1.0).w_full().fill(t.line)).children(s.config.servers.iter().map(|x| {
            let pick = x.clone();
            row()
                .key(format!("saved-{}", x.id))
                .role("button")
                .label(x.name.clone())
                .focusable(true)
                .h(40.0)
                .px(10.0)
                .gap(10.0)
                .center_y()
                .radius(8.0)
                .hover(k.c.hover)
                .on_press(move |s: &mut App| s.connect(pick.clone()))
                .child(icon(&icons::SERVER, 16.0).color(k.c.icon_muted))
                .child(text(x.name.clone()).font(k.ty.text_small_medium).color(k.c.text_base))
                .child(text(if x.ssh.is_empty() { x.base.clone() } else { x.ssh.clone() }).font(t.small()).color(k.c.text_faint).truncate().grow(1.0).min_w(0.0))
        }));
        c = c.child(row().child(Button::new("Back").variant(ButtonVariant::Ghost).control_size(ControlSize::Small).on_press(|s: &mut App| s.screen = Screen::Threads).build(k).key("connect-back")));
    }
    let legal = text("Unofficial. Not affiliated with or endorsed by T3 Tools, Inc.").font(t.small()).color(k.c.text_faint);
    col().w_full().h_full().window_drag().child(col().grow(1.0).center().child(c)).child(row().justify_center().pb(18.0).child(legal))
}
