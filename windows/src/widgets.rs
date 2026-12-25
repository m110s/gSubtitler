//! Small Fluent-style building blocks shared by the tabs.

use crate::fluent::{Fluent, glyph, s};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::Rc;

/// Tooltip na elementu sa id-jem (kao GTK `set_tooltip_text`)
pub trait Tip: Sized {
    fn tip(self, text: impl Into<SharedString>) -> Self;

    /// `None` → bez tooltipa
    fn tip_opt(self, text: Option<impl Into<SharedString>>) -> Self {
        match text {
            Some(t) => self.tip(t),
            None => self,
        }
    }
}

impl<E: StatefulInteractiveElement> Tip for E {
    fn tip(self, text: impl Into<SharedString>) -> Self {
        let text: SharedString = text.into();
        self.tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx))
    }
}

/// Every notification goes through here: thin accent border (red for errors) and
/// rounded corners. The place stays GPUI Kit's own (top right), clear of the buttons below.
pub fn notify(note: Notification, error: bool, window: &mut Window, cx: &mut App) {
    let f = crate::fluent::fluent(cx);
    let edge = if error { f.critical } else { f.accent };
    let note = note.border_color(edge).rounded(px(8.));
    // Deferred: at startup (file from the command line) the window has no Root yet
    window.defer(cx, move |window, cx| window.push_notification(note, cx));
}

/// Button content in WinUI order: icon, then label.
pub fn icon_label(icon: Div, label: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(icon)
        .child(label.into())
}

/// Stavka menija sa tekstom od 14 px i višim redom, kao meniji u Windows 11.
///
/// gpui-component crta natpis stavke sa `text_sm` (0,875 rem = 12,25 px uz rem 14) i to
/// ne može da se podesi spolja; zato je natpis sopstveni element (`ElementItem`).
/// Ponaša se kao `PopupMenuItem::new`: `.action()` (prečica se vidi desno),
/// `.on_click()`, `.disabled()`, `.checked()`.
pub fn menu_item(label: impl Into<SharedString>) -> PopupMenuItem {
    let label: SharedString = label.into();
    let text = label.clone();
    PopupMenuItem::element(move |_, _| {
        div().text_size(s(14.)).py(s(4.)).whitespace_nowrap().child(text.clone())
    })
    .accessibility_label(label)
}

/// Red menija u stilu Windows 11 (Explorer): kolona ikonica levo, natpis, prečica
/// desno sivim slovima. `icon` = `None` ostavlja prazno mesto da se natpisi poravnaju.
/// Prečica je samo natpis — tasteri rade preko akcija prozora.
pub fn menu_row(icon: Option<char>, label: impl Into<SharedString>, shortcut: Option<&'static str>) -> PopupMenuItem {
    let label: SharedString = label.into();
    let text = label.clone();
    PopupMenuItem::element(move |_, cx| {
        let f = crate::fluent::fluent(cx);
        div()
            .flex_1()
            .flex()
            .items_center()
            .gap(s(12.))
            .py(s(4.))
            .text_size(s(14.))
            .whitespace_nowrap()
            .child(div().w(s(16.)).flex().justify_center().children(icon.map(|i| crate::fluent::glyph(i).text_color(f.text1))))
            .child(div().flex_1().child(text.clone()))
            .children(shortcut.map(|k| div().pl(s(24.)).text_size(s(12.)).text_color(f.text3).child(k)))
    })
    .accessibility_label(label)
}

/// Gornji red menija sa dugmadima ikonica (kao Windows 11 Explorer: isecanje,
/// kopiranje…). Klik na dugme izvrši radnju, a red kao stavka menija zatvori meni.
pub fn menu_quick_row(buttons: Vec<(char, &'static str, Rc<dyn Fn(&mut Window, &mut App)>)>) -> PopupMenuItem {
    PopupMenuItem::element(move |_, cx| {
        let f = crate::fluent::fluent(cx).clone();
        div().flex_1().flex().items_center().justify_between().py(s(2.)).children(buttons.iter().enumerate().map(|(ix, (icon, tip, run))| {
            let run = run.clone();
            let hover = f.subtle_hover;
            div()
                .id(("menu-quick", ix))
                .size(s(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .hover(move |d| d.bg(hover))
                .tip(*tip)
                .on_click(move |_, window, cx| run(window, cx))
                .child(crate::fluent::glyph(*icon).text_color(f.text1))
        }))
    })
    .accessibility_label("Quick actions")
}

/// Kartica (kao Adwaita .card u Linux verziji: radius 12 px, 1 px ivica).
pub fn card(f: &Fluent) -> Div {
    div()
        .rounded(px(12.))
        .border_1()
        .border_color(f.stroke)
        .bg(f.card)
}

pub fn vsep(f: &Fluent) -> Div {
    div().flex_none().w(px(1.)).h(s(20.)).mx_1().bg(f.stroke)
}

/// Segmented control: one option selected, the selection marked by a filled
/// segment with an accent pill.
pub fn segmented(
    id: impl Into<SharedString>,
    f: &Fluent,
    options: &[&str],
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let id: SharedString = id.into();
    let on_select = Rc::new(on_select);
    div()
        .flex()
        .flex_none()
        .p(px(2.))
        .gap(px(2.))
        .rounded(px(5.))
        .border_1()
        .border_color(f.stroke)
        .bg(f.subtle_pressed)
        .children(options.iter().enumerate().map(|(ix, label)| {
            let on_select = on_select.clone();
            let is_sel = ix == selected;
            div()
                .id(SharedString::from(format!("{id}-{ix}")))
                .relative()
                .h(s(28.))
                .px_3()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .text_sm()
                .text_color(if is_sel { f.text1 } else { f.text2 })
                .when(is_sel, |d| d.bg(f.card).border_1().border_color(f.stroke))
                .when(!is_sel, |d| d.hover(|s| s.bg(f.subtle_hover)))
                .child(label.to_string())
                .when(is_sel, |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom(px(1.))
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .child(div().flex_1().mx(px(4.)).h(px(3.)).rounded_full().bg(f.accent)),
                    )
                })
                .on_click(move |_, window, cx| on_select(ix, window, cx))
        }))
}

/// WinUI settings card: icon, title and description, control on the right.
pub fn setting_row(
    f: &Fluent,
    icon: char,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
) -> Div {
    card(f)
        .flex()
        .items_center()
        .gap_4()
        .px_4()
        .py_3()
        .min_h(s(64.))
        .child(glyph(icon).text_color(f.text1))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_sm().child(title.into()))
                .child(div().text_xs().text_color(f.text2).child(description.into())),
        )
        .child(control)
}

pub fn section_title(text: impl Into<SharedString>) -> Div {
    div().pt_3().pb_1().text_sm().font_weight(FontWeight::SEMIBOLD).child(text.into())
}

/// WinUI: trajanje razvlačenja crtice izabrane stavke (ComboBoxItemScaleAnimationDuration)
const PILL_DURATION: std::time::Duration = std::time::Duration::from_millis(167);

/// Accent crtica ispod izabrane stavke (WinUI SelectorBarItemPill): 3 px visoka,
/// pri izboru se razvuče sa 4 na 16 px (ScaleX 1 → 4, KeySpline 0,0,0,1).
/// `key` je različit za svaki izbor → animacija kreće iznova kad se izbor promeni.
fn selection_pill(f: &Fluent, key: String) -> impl IntoElement {
    div()
        .absolute()
        .bottom(px(2.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div().h(px(3.)).rounded_full().bg(f.accent).with_animation(
                ElementId::Name(key.into()),
                Animation::new(PILL_DURATION).with_easing(ease_out_quint()),
                |d, delta| d.w(s(4. + 12. * delta)),
            ),
        )
}

/// Top of a dialog with pages (Preferences): the title and the tabs as folders on one
/// surface that slowly darkens from the dialog's own color at the top to the line under
/// the tabs, so the strip has no upper edge. The selected tab has the dialog's color, a
/// border on top and the sides and no line below, so it opens into the page; accent pill
/// under its label. For dialogs on `chrome_solid` with `.pt(px(0.))` and no `.title()`,
/// edge to edge (the dialog adds only its ✕).
pub fn dialog_tabs(
    id: impl Into<SharedString>,
    f: &Fluent,
    title: &str,
    items: &[(char, &str)],
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let id: SharedString = id.into();
    let on_select = Rc::new(on_select);
    let strip = f.chrome_solid.blend(black().opacity(if f.dark { 0.25 } else { 0.055 }));
    // Dark theme: `stroke` is darker than the background and can't be seen
    let line = if f.dark { white().opacity(0.12) } else { black().opacity(0.12) };
    let hover = f.subtle_hover;
    let tabs = div()
        .relative()
        .w_full()
        .h(s(46.))
        .pt(s(6.))
        .px(s(12.))
        .flex()
        // The line under the strip; the selected tab is drawn over it
        .child(div().absolute().left_0().right_0().bottom_0().h(px(1.)).bg(line))
        .children(items.iter().enumerate().map(|(ix, (ch, label))| {
            let on_select = on_select.clone();
            let is_sel = ix == selected;
            div()
                .id(SharedString::from(format!("{id}-{ix}")))
                .relative()
                .flex_1()
                .h_full()
                .px(s(12.))
                .flex()
                .items_center()
                .justify_center()
                .gap(s(8.))
                .rounded_t(px(8.))
                .cursor_pointer()
                .map(|d| {
                    if is_sel {
                        d.bg(f.chrome_solid)
                            .border_t_1()
                            .border_l_1()
                            .border_r_1()
                            .border_color(line)
                            .text_color(f.text1)
                            .font_weight(FontWeight::SEMIBOLD)
                    } else {
                        d.text_color(f.text2).hover(move |st| st.bg(hover).text_color(f.text1))
                    }
                })
                .child(glyph(*ch))
                .child(label.to_string())
                .when(is_sel, |d| d.child(selection_pill(f, format!("{id}-pill-{ix}"))))
                .on_click(move |_, window, cx| on_select(ix, window, cx))
        }));
    div()
        .w_full()
        .flex_none()
        // The dialog's inner corners (radius 8, border 1)
        .rounded_t(px(7.))
        .bg(linear_gradient(180., linear_color_stop(f.chrome_solid, 0.1), linear_color_stop(strip, 1.)))
        .child(dialog_title(title))
        .child(tabs)
}

/// The title of a dialog without `.title()` (see `dialog_tabs`), same place and size as
/// the component's own; edge to edge
pub fn dialog_title(title: &str) -> Div {
    div()
        .px(px(16.))
        .pt(px(16.))
        .pb(px(8.))
        .text_base()
        .line_height(relative(1.25))
        .font_weight(FontWeight::SEMIBOLD)
        .truncate()
        .child(title.to_string())
}

/// Darkening of the sidebar's top (title + tabs) between two heights, 0 = top of the
/// title, 1 = line under the tabs. A layer over `chrome`, which is transparent on Mica.
pub fn sidebar_shade(f: &Fluent, from: f32, to: f32) -> Background {
    let full = if f.dark { 0.25 } else { 0.055 };
    linear_gradient(
        180.,
        linear_color_stop(black().opacity(full * from), 0.),
        linear_color_stop(black().opacity(full * to), 1.),
    )
}

/// The title part of the sidebar in the title bar: the darkening starts here and
/// continues in `sidebar_tabs`
pub fn sidebar_title_shade(f: &Fluent) -> Div {
    div().absolute().inset_0().bg(sidebar_shade(f, 0., 0.5))
}

/// Main tabs of the sidebar as folders, the same as `dialog_tabs`: the title above and
/// the strip are one surface that slowly darkens down to the line, the selected tab has
/// a border on top and the sides, no line below and no darkening, so it opens into the
/// content. It has no background of its own (Mica shows through), so the darkening and
/// the line are drawn around it and not under it.
pub fn sidebar_tabs(
    id: impl Into<SharedString>,
    f: &Fluent,
    items: &[(char, &str)],
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    const HEIGHT: f32 = 46.;
    const TOP: f32 = 6.;
    let id: SharedString = id.into();
    let on_select = Rc::new(on_select);
    // Dark theme: `stroke` is darker than the background and can't be seen
    let line = if f.dark { white().opacity(0.12) } else { black().opacity(0.12) };
    let hover = f.subtle_hover;
    let shaded = |d: Div| d.bg(sidebar_shade(f, 0.5, 1.)).border_b_1().border_color(line);
    let edge = || shaded(div().w(s(12.)).flex_none().h_full());
    div()
        .w_full()
        .h(s(HEIGHT))
        .flex_none()
        .flex()
        .child(edge())
        .children(items.iter().enumerate().map(|(ix, (ch, label))| {
            let on_select = on_select.clone();
            let is_sel = ix == selected;
            let tab = div()
                .id(SharedString::from(format!("{id}-{ix}")))
                .relative()
                .w_full()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .gap(s(8.))
                .rounded_t(px(8.))
                .cursor_pointer()
                .map(|d| {
                    if is_sel {
                        d.border_t_1()
                            .border_l_1()
                            .border_r_1()
                            .border_color(line)
                            .text_color(f.text1)
                            .font_weight(FontWeight::SEMIBOLD)
                    } else {
                        d.text_color(f.text2).hover(move |st| st.bg(hover).text_color(f.text1))
                    }
                })
                .child(glyph(*ch).text_color(f.accent))
                .child(label.to_string())
                .when(is_sel, |d| d.child(selection_pill(f, format!("{id}-pill-{ix}"))))
                .on_click(move |_, window, cx| on_select(ix, window, cx));
            let above = div().w_full().h(s(TOP)).flex_none();
            let column = div().flex_1().h_full().flex().flex_col();
            if is_sel {
                column.child(above.bg(sidebar_shade(f, 0.5, 0.5 + 0.5 * TOP / HEIGHT))).child(tab)
            } else {
                shaded(column).child(above).child(tab)
            }
        }))
        .child(edge())
}

/// Jedan izbor od nekoliko vrednosti (Light / Auto / Dark) kao
/// WinUI (Community Toolkit) Segmented, razvučen na punu širinu.
pub fn toggle_group(
    id: impl Into<SharedString>,
    f: &Fluent,
    labels: &[&str],
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    segmented_with(id.into(), f, labels, |ix| ix == selected, on_select)
}

/// Segmented: siva podloga sa ivicom; izabrana stavka = kartica + accent crtica
fn segmented_with(
    id: SharedString,
    f: &Fluent,
    labels: &[&str],
    is_on: impl Fn(usize) -> bool,
    on_click: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let on_click = Rc::new(on_click);
    div()
        .w_full()
        .flex()
        .p(px(2.))
        .gap(px(2.))
        .rounded(px(5.))
        .border_1()
        .border_color(f.stroke)
        .bg(f.subtle_pressed)
        .children(labels.iter().enumerate().map(|(ix, label)| {
            let on_click = on_click.clone();
            let is_sel = is_on(ix);
            div()
                .id(SharedString::from(format!("{id}-{ix}")))
                .relative()
                .flex_1()
                .h(s(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .text_color(if is_sel { f.text1 } else { f.text2 })
                .when(is_sel, |d| d.bg(f.card).border_1().border_color(f.stroke))
                .when(!is_sel, |d| d.hover(|st| st.bg(f.subtle_hover)))
                .child(label.to_string())
                .when(is_sel, |d| d.child(selection_pill(f, format!("{id}-pill-{ix}"))))
                .on_click(move |_, window, cx| on_click(ix, window, cx))
        }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    /// Adwaita "suggested-action": puna accent boja
    Suggested,
    /// Adwaita "destructive-action": crvena
    Destructive,
}

/// Veliko dugme na dnu glavnog panela (Remove file / Process file): 250×40
pub fn action_button(
    id: impl Into<ElementId>,
    f: &Fluent,
    kind: ActionKind,
    label: impl Into<SharedString>,
    disabled: bool,
) -> Stateful<Div> {
    let (bg, fg, hover) = match kind {
        ActionKind::Suggested => (f.accent, f.on_accent, f.accent.opacity(0.88)),
        ActionKind::Destructive => (f.critical.opacity(0.16), f.critical, f.critical.opacity(0.24)),
    };
    div()
        .id(id.into())
        .w(s(250.))
        .h(s(40.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(bg)
        .text_color(fg)
        .font_weight(FontWeight::BOLD)
        .child(label.into())
        .when(disabled, |d| d.opacity(0.45))
        .when(!disabled, |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
}

/// Preferences / dialog row height (Adwaita ActionRow)
pub const ROW_HEIGHT: f32 = 55.;

/// Group with a title (and an optional description / suffix), rows in a card
pub fn group(
    f: &Fluent,
    title: &str,
    description: Option<&str>,
    suffix: Option<AnyElement>,
    rows: Vec<AnyElement>,
    in_card: bool,
) -> Div {
    let count = rows.len();
    let header = div()
        .flex()
        .items_end()
        .gap(s(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(s(2.))
                .child(div().font_weight(FontWeight::BOLD).child(title.to_string()))
                .when_some(description, |d, text| d.child(div().text_sm().text_color(f.text2).child(text.to_string()))),
        )
        .when_some(suffix, |d, s| d.child(s));
    let body = if in_card {
        card(f)
            .overflow_hidden()
            .children(rows.into_iter().enumerate().map(|(i, r)| {
                div().when(i + 1 < count, |d| d.border_b_1().border_color(f.divider)).child(r)
            }))
            .into_any_element()
    } else {
        div().flex().flex_col().children(rows).into_any_element()
    };
    div().flex().flex_col().gap(s(12.)).child(header).child(body)
}

pub fn row() -> Div {
    div().min_h(s(ROW_HEIGHT)).pl(s(12.)).pr(s(8.)).flex().items_center().gap(s(12.))
}

pub fn row_title(f: &Fluent, title: &str, subtitle: Option<&str>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .py(s(6.))
        .flex()
        .flex_col()
        .child(div().child(title.to_string()))
        .when_some(subtitle, |d, sub| d.child(div().text_xs().text_color(f.text2).child(sub.to_string())))
}

/// Jedna ćelija: ikonica, naslov, vrednost (Linux: ActionRow sa prefiksom)
pub struct Cell {
    pub icon: char,
    pub title: &'static str,
    pub value: String,
    pub tooltip: Option<String>,
}

pub fn cell(icon: char, title: &'static str, value: impl Into<String>) -> Cell {
    Cell { icon, title, value: value.into(), tooltip: None }
}

/// Kartica sa redovima od po N ćelija (Linux: ActionRow-ovi jedan pored drugog)
pub fn pairs<const N: usize>(f: &Fluent, rows: Vec<[Cell; N]>) -> Div {
    let count = rows.len();
    card(f)
        .overflow_hidden()
        .children(rows.into_iter().enumerate().map(|(i, row)| pair_row(f, row).when(i + 1 < count, |d| d.border_b_1().border_color(f.divider))))
}

/// Jedan red ćelija (ikonica, naslov, vrednost) bez kartice oko njega
pub fn pair_row<const N: usize>(f: &Fluent, row: [Cell; N]) -> Div {
    div().flex().children(row.into_iter().enumerate().map(|(j, c)| {
        div()
            .id(SharedString::from(format!("cell-{}-{}", c.title, j)))
            .flex_1()
            .min_w_0()
            .px(s(12.))
            .py(s(9.))
            .flex()
            .items_center()
            .gap(s(12.))
            .when_some(c.tooltip.clone(), |d, t| d.tip(t))
            .child(glyph(c.icon).text_color(f.accent))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().child(c.title))
                    .child(div().text_xs().text_color(f.text2).truncate().child(c.value)),
            )
    }))
}

/// Trajanje GtkRevealer SlideDown animacije (Linux: sort / filter / clipboard 300 ms)
pub const REVEAL_DURATION: std::time::Duration = std::time::Duration::from_millis(300);

/// Stanje „revealer-a“ (GtkRevealer SlideDown): sadržaj klizi odozgo i gura
/// ono ispod sebe. Visina sadržaja se meri pri crtanju, pa se animira visina
/// spoljnog okvira od 0 do pune (i nazad pri zatvaranju).
#[derive(Default)]
pub struct Reveal {
    open: bool,
    changed: Option<std::time::Instant>,
    anim: u64,
    height: Rc<std::cell::Cell<f32>>,
}

impl Reveal {
    /// Uskladi sa željenim stanjem (poziva se iz render-a); vraća da li se promenilo
    pub fn sync(&mut self, open: bool) -> bool {
        if self.open == open {
            return false;
        }
        self.open = open;
        self.changed = Some(std::time::Instant::now());
        self.anim += 1;
        true
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Otvoren, ili se još zatvara
    pub fn visible(&self) -> bool {
        self.open || self.changed.is_some_and(|t| t.elapsed() < REVEAL_DURATION)
    }

    /// `content` se gradi samo dok je vidljiv
    pub fn render(&self, id: &'static str, content: impl FnOnce() -> AnyElement) -> AnyElement {
        if !self.visible() {
            return div().into_any_element();
        }
        let open = self.open;
        let animating = self.changed.is_some_and(|t| t.elapsed() < REVEAL_DURATION);
        let measured = self.height.clone();
        let height = self.height.clone();
        let inner = div()
            .flex_none()
            .flex()
            .flex_col()
            .overflow_hidden()
            .justify_end()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(b) = bounds.first() {
                    measured.set(f32::from(b.size.height));
                }
            })
            .child(div().flex_none().child(content()));
        if !animating && open {
            return inner.into_any_element();
        }
        // GtkRevealer: ease-out-cubic u oba smera
        let animation = Animation::new(REVEAL_DURATION).with_easing(|t: f32| 1. - (1. - t).powi(3));
        inner
            .with_animation(ElementId::NamedInteger(id.into(), self.anim), animation, move |d, delta| {
                let progress = if open { delta } else { 1. - delta };
                d.h(px(height.get() * progress))
            })
            .into_any_element()
    }
}

/// Polje za unos sa tankim okvirom u boji akcenta kad ima fokus (umesto debelog
/// focus ring-a GPUI Kit-a; korisnik: „tanji okvir“)
pub fn text_input(
    state: &Entity<gpui_kit::component::input::InputState>,
    f: &Fluent,
    window: &Window,
    cx: &App,
) -> gpui_kit::component::input::Input {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    gpui_kit::component::input::Input::new(state)
        .focus_bordered(false)
        .when(focused, |i| i.border_color(f.accent))
}

// ── Meniji sa senkom (Windows 11) ───────────────────────────────────────────

/// Senka menija kao Windows 11 flyout (CSS ~ `0 8px 16px`, ovde je blur sigma = pola
/// CSS vrednosti). GPUI Kit meniji imaju samo tanku senku od 2–3 px; ova ide ispod
/// nje i podiže meni od prozora.
pub fn menu_shadow(f: &Fluent) -> Vec<BoxShadow> {
    let (wide, near) = if f.dark { (0.5, 0.3) } else { (0.2, 0.1) };
    vec![
        BoxShadow::new(px(0.), px(8.), hsla(0., 0., 0., wide)).blur_radius(px(8.)),
        BoxShadow::new(px(0.), px(2.), hsla(0., 0., 0., near)).blur_radius(px(2.)),
    ]
}

/// Zaobljenje menija (GPUI Kit: `theme.radius`, najviše 8 px) — senka mora da prati ivicu
pub fn menu_radius(cx: &App) -> Pixels {
    use gpui_kit::component::ActiveTheme as _;
    cx.theme().radius.min(px(8.))
}

/// Padajući meni (kao `dropdown_menu_with_anchor`) sa senkom [`menu_shadow`].
/// Isto ponašanje: meni se pravi pri otvaranju, zatvara se posle klika na stavku.
pub fn shadow_dropdown(
    id: impl Into<SharedString>,
    anchor: Anchor,
    trigger: gpui_kit::component::button::Button,
    f: &Fluent,
    window: &mut Window,
    cx: &mut App,
    builder: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
) -> gpui_kit::component::popover::Popover {
    let id: SharedString = id.into();
    let builder = Rc::new(builder);
    let menu_state = window.use_keyed_state(SharedString::from(format!("{id}-menu")), cx, |_, _| None::<Entity<PopupMenu>>);
    gpui_kit::component::popover::Popover::new(id)
        .appearance(false)
        .overlay_closable(false)
        .trigger(trigger)
        .anchor(anchor)
        .rounded(menu_radius(cx))
        .shadow(menu_shadow(f))
        .content(move |_, window, cx| {
            if let Some(menu) = menu_state.read(cx).clone() {
                return menu;
            }
            let builder = builder.clone();
            let menu = PopupMenu::build(window, cx, move |menu, window, cx| builder(menu, window, cx));
            menu.focus_handle(cx).focus(window, cx);
            // Weak: meni živi u menu_state, jaka referenca bi napravila krug
            let popover = cx.entity().downgrade();
            let state = menu_state.downgrade();
            window
                .subscribe(&menu, cx, move |_, _: &DismissEvent, window, cx| {
                    if let Some(popover) = popover.upgrade() {
                        popover.update(cx, |p, cx| p.dismiss(window, cx));
                    }
                    let _ = state.update(cx, |s, _| *s = None);
                })
                .detach();
            menu_state.update(cx, |s, _| *s = Some(menu.clone()));
            menu
        })
}
