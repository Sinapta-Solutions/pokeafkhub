use gtk::prelude::*;
use gtk4 as gtk;

fn heading(title: &str) -> gtk::Label {
    let title = gtk::Label::new(Some(title));
    title.add_css_class("hub-page-title");
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title
}

pub(crate) fn frame(title: &str) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 16);
    root.add_css_class("hub-page-frame");
    root.append(&heading(title));
    root
}

pub(crate) fn note(value: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(value));
    label.add_css_class("hub-page-note");
    label.set_xalign(0.0);
    label.set_wrap(true);
    label
}

pub(crate) struct LivesPage {
    pub(crate) root: gtk::Box,
    pub(crate) twitch: gtk::Entry,
    pub(crate) kick: gtk::Entry,
    pub(crate) open: gtk::Button,
    pub(crate) discover: gtk::Button,
    pub(crate) auto: gtk::CheckButton,
    pub(crate) status: gtk::Label,
}

fn channel_card(platform: &str, example: &str) -> (gtk::Box, gtk::Entry) {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    card.add_css_class("hub-live-card");
    card.set_hexpand(true);

    let title = gtk::Label::new(Some(platform));
    title.add_css_class("hub-live-platform");
    title.set_xalign(0.0);
    card.append(&title);

    let channels = gtk::Entry::new();
    channels.set_max_length(64);
    channels.set_placeholder_text(Some(example));
    channels.update_property(&[gtk::accessible::Property::Label(match platform {
        "TWITCH" => "Canais da Twitch, no máximo dois",
        _ => "Canais da Kick, no máximo dois",
    })]);
    card.append(&channels);
    (card, channels)
}

fn promotion_card(platform: &str, prices: [[&str; 4]; 3]) -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    card.add_css_class("hub-live-card");
    card.set_hexpand(true);

    let title = gtk::Label::new(Some(platform));
    title.add_css_class("hub-live-platform");
    title.set_xalign(0.0);
    card.append(&title);

    let table = gtk::Grid::new();
    table.set_column_spacing(8);
    table.set_row_spacing(5);
    for (column, value) in ["Bônus", "1h", "3h", "5h", "10h"].into_iter().enumerate() {
        let label = gtk::Label::new(Some(value));
        label.add_css_class("hub-live-table-header");
        label.set_xalign(if column == 0 { 0.0 } else { 1.0 });
        label.set_hexpand(true);
        table.attach(&label, column as i32, 0, 1, 1);
    }
    for (row, (reward, values)) in ["+10% Drop", "+10% XP", "+10% Captura"]
        .into_iter()
        .zip(prices)
        .enumerate()
    {
        let label = gtk::Label::new(Some(reward));
        label.add_css_class("hub-live-reward");
        label.set_xalign(0.0);
        label.set_hexpand(true);
        table.attach(&label, 0, row as i32 + 1, 1, 1);
        for (column, price) in values.into_iter().enumerate() {
            let label = gtk::Label::new(Some(price));
            label.add_css_class("hub-live-price");
            label.set_xalign(1.0);
            label.set_hexpand(true);
            table.attach(&label, column as i32 + 1, row as i32 + 1, 1, 1);
        }
    }
    card.append(&table);
    card
}

pub(crate) fn lives_page() -> LivesPage {
    let root = frame("Lives e bônus");
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .hexpand(true)
        .vexpand(true)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    scroll.set_child(Some(&content));
    root.append(&scroll);

    content.append(&note(
        "Informe até dois canais por plataforma, separados por vírgula. As páginas oficiais abrem em um perfil próprio da Conta selecionada; entre na plataforma pelo navegador.",
    ));
    content.append(&note(
        "A busca consulta uma vez os canais ao vivo dos painéis Twitch e Kick do jogo.",
    ));
    let auto = gtk::CheckButton::with_label("Abrir novas lives parceiras automaticamente");
    auto.set_halign(gtk::Align::Start);
    content.append(&auto);
    content.append(&note(
        "Ative por conta. As páginas oficiais só abrem quando o Jogo estiver livre; a reprodução e o resgate ficam sob seu controle.",
    ));
    let discover = gtk::Button::with_label("Buscar e abrir lives parceiras");
    discover.add_css_class("hub-log-button");
    discover.set_halign(gtk::Align::Start);
    content.append(&discover);

    let (twitch_card, twitch) = channel_card("TWITCH", "ex.: paniclegends, jubilausz");
    let (kick_card, kick) = channel_card("KICK", "ex.: bio1uc, orochdgwr");
    let channels = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    channels.append(&twitch_card);
    channels.append(&kick_card);
    content.append(&channels);

    let open = gtk::Button::with_label("ABRIR CANAIS INFORMADOS");
    open.add_css_class("hub-log-button");
    open.set_halign(gtk::Align::Start);
    content.append(&open);

    let status = note("");
    status.add_css_class("hub-live-status");
    status.set_visible(false);
    content.append(&status);

    let promotions = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let promotion_title = gtk::Label::new(Some("Pontos do canal por resgate"));
    promotion_title.add_css_class("hub-live-platform");
    promotion_title.set_xalign(0.0);
    content.append(&promotion_title);
    promotions.append(&promotion_card(
        "TWITCH",
        [
            ["200", "550", "900", "1.700"],
            ["300", "800", "1.300", "2.500"],
            ["450", "1.250", "2.000", "3.800"],
        ],
    ));
    promotions.append(&promotion_card(
        "KICK",
        [
            ["110", "300", "500", "950"],
            ["170", "450", "700", "1.400"],
            ["250", "700", "1.100", "2.100"],
        ],
    ));
    content.append(&promotions);
    content.append(&note(
        "Em Jogo → BÔNUS DE LIVE, vincule a conta e confira os canais parceiros. Assista pelo canal e resgate o bônus no menu de pontos do próprio canal. Depois, confira no PokéAFK o bônus creditado: até 48 h podem ficar guardadas por bônus.",
    ));

    LivesPage {
        root,
        twitch,
        kick,
        open,
        discover,
        auto,
        status,
    }
}
